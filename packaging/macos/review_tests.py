#!/usr/bin/env python3
"""Exercise the local preview installer with a disposable home and a tiny unsigned Rust input."""
import os
from pathlib import Path
import plistlib
import shutil
import subprocess
import sys
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[2]


@unittest.skipUnless(sys.platform == "darwin", "requires macOS app bundles and codesign")
class ReviewInstall(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name).resolve()
        home = self.root / "test home"
        self.bundle = home / "Applications/Craftone Preview.app"
        self.profile = home / "Library/Application Support/LightCraft Preview"
        self.binary = self.bundle / "Contents/MacOS/Craftone"
        self.env = dict(os.environ, HOME=str(home), CARGO_NET_OFFLINE="true", LIGHTCRAFT_BUILD_SHA="test")
        self.env.setdefault("RUSTUP_HOME", str(Path.home() / ".rustup"))
        for key in ["LIGHTCRAFT_REVIEW_IDENTITY", "CRAFT_FONTS_DIR", "LIGHTCRAFT_VERSION"]:
            self.env.pop(key, None)
        for name in ["packaging/env.sh", "packaging/macos/review.sh", "packaging/macos/Info.plist.in",
                     "packaging/macos/entitlements.plist", "assets/app-icon/lightcraft.icns", "assets/fonts/OFL-Inter.txt"]:
            dest = self.root / name
            dest.parent.mkdir(exist_ok=True, parents=True)
            shutil.copy2(ROOT / name, dest)
        (self.root / "Cargo.toml").write_text("""[workspace.package]
version = "0.1.0"
[package]
name = "lightcraft"
version.workspace = true
edition = "2024"
[[bin]]
name = "craftone"
path = "src/main.rs"
[features]
heif = []
""")
        (self.root / "src").mkdir()
        self.source = self.root / "src/main.rs"
        self.source.write_text('fn main() { std::io::stdin().read_line(&mut String::new()).unwrap(); }')
        subprocess.run(["cargo", "generate-lockfile", "--offline"], cwd=self.root, env=self.env, check=True)
        self.review("--debug")

    def review(self, mode, error=None, **env):
        result = subprocess.run(["/bin/bash", "packaging/macos/review.sh", mode], cwd=self.root,
                                env={**self.env, **env}, text=True, stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
        if error is None:
            self.assertEqual(result.returncode, 0, result.stdout)
        else:
            self.assertNotEqual(result.returncode, 0, result.stdout)
            self.assertIn(error, result.stdout)
        return result.stdout

    def test_replace_only_a_closed_bundle_keep_its_file_id_and_profile(self):
        directory = self.bundle.stat().st_ino
        original = self.binary.read_bytes()
        marker = self.profile / "config/marker"
        marker.write_text("retain")
        with subprocess.Popen([self.binary], stdin=subprocess.PIPE, env=self.env) as running:
            try:
                self.assertIn("Unchanged", self.review("--from-debug"))
                self.source.write_text('fn main() { println!("another build"); }')
                self.review("--debug", "before installing a changed build")
                self.assertEqual(original, self.binary.read_bytes())
            finally:
                running.communicate(input=b"\n", timeout=10)
        self.review("--from-debug")
        subprocess.run(["codesign", "--verify", "--strict", "--deep", self.bundle], check=True)
        self.assertNotEqual(original, self.binary.read_bytes())
        self.assertEqual(directory, self.bundle.stat().st_ino)
        self.assertEqual(marker.read_text(), "retain")
        plist = plistlib.loads((self.bundle / "Contents/Info.plist").read_bytes())
        self.assertEqual(plist["LSEnvironment"]["LIGHTCRAFT_LIBRARY"], str(self.profile / "Review.lclib"))

    def test_only_a_craftone_package_can_update_the_existing_preview(self):
        # A stale upstream artifact can still be correctly signed. Verify the release
        # identity before installing it, then keep the preview's own identity and data.
        package = self.root / "target/workspace-release/installed/Craftone.app"
        shutil.copytree(self.bundle, package)
        installed = self.bundle / "Contents/Info.plist"
        before = plistlib.loads(installed.read_bytes())
        metadata = plistlib.loads((self.root / "packaging/macos/Info.plist.in").read_bytes())
        release_id = metadata["CFBundleIdentifier"]
        metadata.update(CFBundleVersion="0.1.0", CFBundleShortVersionString="0.1.0",
                        CraftoneVersion="0.1.0", CraftoneBuildCommit="from-package")

        def sign_fixture(identifier):
            metadata["CFBundleIdentifier"] = identifier
            (package / "Contents/Info.plist").write_bytes(plistlib.dumps(metadata))
            subprocess.run(["codesign", "--force", "--sign", "-", package], check=True, capture_output=True)

        sign_fixture("ai.storyteller.lightcraft")
        self.review("--from-package", "Expected the packaged Craftone app")
        self.assertEqual(before, plistlib.loads(installed.read_bytes()))
        sign_fixture(release_id)
        self.review("--from-package")
        after = plistlib.loads(installed.read_bytes())
        self.assertEqual(after["CraftoneBuildCommit"], "from-package")
        self.assertNotEqual(after["CFBundleIdentifier"], release_id)
        self.assertEqual(after["CFBundleIdentifier"], before["CFBundleIdentifier"])
        self.assertEqual(after["LSEnvironment"], before["LSEnvironment"])

    def test_a_pin_cannot_silently_fall_back_to_ad_hoc_or_another_signer(self):
        original = self.binary.read_bytes()
        pin = self.profile / ".development-identity"
        pin.write_text("0" * 40 + "\n")
        self.review("--from-debug", "different signing identity", LIGHTCRAFT_REVIEW_IDENTITY="-")
        self.review("--from-debug", "identity is unavailable")
        pin.write_text("invalid")
        self.review("--from-debug", "Invalid development certificate")
        self.assertEqual(original, self.binary.read_bytes())


if __name__ == "__main__":
    unittest.main()
