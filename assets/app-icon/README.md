# Craftone application icon

The source is the graphite dial in [the brand kit](../../docs/brand/craftone-icon-graphite.svg).
The internal filenames retain the upstream stem for build tooling. The desktop identifier is
`io.github.rankangkang.craftone`. The white dial and both wordmarks are in [docs/brand](../../docs/brand/).

Run `bash packaging/icons.sh` with librsvg, Cargo and macOS iconutil to build the Linux
hicolor set, Windows ICO and padded macOS icons. Run `python3 packaging/nightly-icons.py`
to derive the Nightly variants, then `python3 packaging/nightly-icons-tests.py` to check them.
