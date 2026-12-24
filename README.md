<p align="center"><img src="assets/mass-move.png" width="140" alt=""></p>

# Mass Move

Moves files out of a folder, and all its subfolders, into another folder: those of one type, those with a word in the name, or both. For Linux and Windows.

![The window of Mass Move](docs/light-ready.png)

Choose where the files are, where they should go and which ones: all the PDFs, everything with "receipt" in the name, or only the PDFs with "receipt" in the name. The app tells how many it found; one more click moves them.

- **File types**: the common ones are ready to click, any other can be typed (`gcode`, `tar.gz`…). JPG also finds `.jpeg`, TIFF also `.tif`.
  A second click on a type removes it.
- **Name**: a word, or any piece of text, to look for anywhere in the file name, extension included. "Match case" decides whether
  `Receipt` also finds `receipt` and `RECEIPT`. Without a type, files of every type are moved.
- **Presets**: save a move you repeat and call it back with one click. The last operation is always listed, saved or not.
- Italian on Italian systems, English elsewhere; light or dark like the system.

## Install

Get the files from the Releases page. There is nothing to install.

- **Windows**: unpack the `.zip` and open `mass-move.exe`. The program is not signed, so Windows may ask to confirm the first time.
- **Linux**: unpack the `.tar.gz` and run `./mass-move` (glibc 2.36 or newer: Debian 12, Ubuntu 23.04…).

From 0.1.1 on the app updates itself. When it starts it asks GitHub for the latest release (nothing else is sent) and installs it
only if you say yes. If you answer "Later", that version is not announced again: it waits in the button at the bottom left, which
otherwise looks for updates.

## What it does with your files

- **Nothing is overwritten.** If a name is taken, the file gets a number: `clip (1).mp4`.
- All files end up directly in the destination: the subfolders are not recreated there.
- Hidden files and folders, trash included, and links are left alone.
- If the destination is inside the source, what is already in it stays where it is.
- On the same disk a move is immediate. To another disk the file is copied, and the original is deleted only once the copy is complete; dates are kept.
- "Stop" can interrupt a copy halfway: that file stays where it was. Files already moved stay moved.

Presets are in `~/.config/mass-move/presets.json` (Linux) or `%APPDATA%\mass-move\presets.json` (Windows).

## Build

With [Rust](https://rustup.rs):

    cargo run --release
    cargo test
    bash build-all.sh      # packages for Linux and Windows in dist/ (needs mingw-w64)

| File | What it does |
| --- | --- |
| `src/mover.rs` | finds the files and moves them |
| `src/formats.rs` | the file types, and how names are matched by type and word |
| `src/store.rs` | presets and last operation |
| `src/update.rs`, `src/app/updater.rs` | finds, checks and installs new versions |
| `src/app.rs`, `src/widgets.rs`, `src/theme.rs` | the window |
| `src/lang.rs` | Italian and English |
| `tools/make_icons.py` | makes the app icon and the icon fonts |

## Release

1. Set `version` in `Cargo.toml` and run `cargo build`, so that `Cargo.lock` follows.
2. Add a section with the news to `CHANGELOG.md`, for example `## 0.2`.
3. Commit, then `git tag v0.2` and `git push origin main --tags`.

`.github/workflows/release.yaml` tests, builds and publishes it.

## Licence

GPL 3.0 or later. The fonts are Roboto Flex (OFL 1.1) and Material Symbols (Apache 2.0); see `assets/licenses/`.
