---
title: Install Craftone
description: Download Craftone for Windows 11, macOS or Linux, install it, and open your photo library.
order: 10
verified: 0.7.1
---

Craftone is an independent fork of LightCraft 0.23.0. Check the [Craftone releases](https://github.com/rankangkang/lightcraft/releases) for a build for your system. If none is available, [build from source](../../../README.md#quick-start). The file names below use the Craftone version.

## Windows 11

1. Open the [latest release](https://github.com/rankangkang/lightcraft/releases/latest).
2. Download `craftone-<version>-windows-x64.msi`. It fits most PCs (Intel and AMD, 64-bit).
3. Run the file. The first page asks who to install Craftone for. **Only for me** is the default: it needs no administrator permission and installs to `%LOCALAPPDATA%\Programs\rankangkang\Craftone`. **Everyone on this computer** asks for an administrator and installs to `C:\Program Files\rankangkang\Craftone` (`Program Files (x86)` for the 32-bit build). Upgrades stay in the folder you chose.
4. At the end, choose the option to start Craftone.

For a Snapdragon or other Arm PC, download `craftone-<version>-windows-arm64.msi` instead. For a 32-bit Windows, download `craftone-<version>-windows-x86.msi`.

To run it without installing, download `craftone-<version>-windows-x64-portable.zip`. Look for `arm64` or `x86` in the file name for other architectures.

## macOS

1. Download `craftone-<version>-macos-universal.dmg`. A universal build runs on Apple silicon and Intel Macs.
2. Open the file and install Craftone.

## Linux

The release has these files for `x86_64` and `aarch64` (Arm). Replace `x86_64` with `aarch64` on Arm.

| File                                         | Notes                                                    |
|----------------------------------------------|----------------------------------------------------------|
| `craftone-<version>-linux-x86_64.AppImage` | Runs anywhere.                                           |
| `craftone-<version>-linux-x86_64.flatpak`  | Sandboxed. Install with `flatpak install --user <file>`. |
| `craftone-<version>-linux-x86_64.deb`      | For Debian and Ubuntu.                                   |
| `craftone-<version>-linux-x86_64.rpm`      | For Fedora, RHEL and openSUSE.                           |
| `craftone-<version>-linux-x86_64.tar.gz`   | Unpack anywhere.                                         |

On a Wayland desktop, Craftone runs through XWayland when it is available, because only X11 gives it file drag-and-drop.

## In a web browser

The web package is `craftone-web-<version>.zip`, a static site that runs Craftone in a modern browser. Host it on any static web server.

## First run

1. Start Craftone. It opens your library at `~/Pictures/LightCraft Library`. A new library starts with demo photos.
2. To bring in your own photos, see [Import photos](../guides/import-photos.md).

## Still stuck?

Open an issue in the [issue tracker](https://github.com/rankangkang/lightcraft/issues).
