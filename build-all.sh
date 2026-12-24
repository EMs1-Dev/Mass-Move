#!/usr/bin/env bash
# Crea i pacchetti di Mass Move nella cartella dist/:
#   mass-move-<versione>-linux-x86_64.tar.gz
#   mass-move-<versione>-windows-x86_64.zip
#
# Uso:
#   bash build-all.sh            Linux e Windows
#   bash build-all.sh linux      solo Linux
#   bash build-all.sh windows    solo Windows (serve mingw-w64)
#
# Compilato in locale, il programma per Linux potrebbe non partire su distro più
# vecchie della tua: quello delle release è compilato su Debian 12.
set -euo pipefail

cd "$(dirname "$(readlink -f "$0")")"

WIN_TARGET=x86_64-pc-windows-gnu
DIST=dist

info() { printf '\n\033[1;36m==> %s\033[0m\n' "$*"; }
fail() { printf '\033[1;31mXX  %s\033[0m\n' "$*"; exit 1; }
have() { command -v "$1" >/dev/null 2>&1; }

name=$(sed -n 's/^name *= *"\(.*\)"/\1/p' Cargo.toml | head -n1)
version=$(sed -n 's/^version *= *"\(.*\)"/\1/p' Cargo.toml | head -n1)

what=${1:-all}
case $what in
  all | linux | windows) ;;
  *) fail "Uso: bash build-all.sh [linux|windows]" ;;
esac
have cargo || fail "cargo non trovato: installa Rust da https://rustup.rs"
mkdir -p "$DIST"

# Prepara una cartella pulita con le licenze.
start_folder() {
  rm -rf "${DIST:?}/${1:?}"
  mkdir -p "$DIST/$1/licenses"
  cp LICENSE "$DIST/$1/LICENSE.txt"
  cp assets/licenses/*.txt "$DIST/$1/licenses/"
}

build_linux() {
  info "Linux x86_64"
  cargo build --release --locked
  local folder="$name-$version-linux-x86_64"
  start_folder "$folder"
  cp "target/release/$name" assets/mass-move.png "$DIST/$folder/"
  cat >"$DIST/$folder/$name.desktop" <<END
[Desktop Entry]
Type=Application
Name=Mass Move
Comment=Move files into one folder, by type or by name
Comment[it]=Sposta i file in una sola cartella, per tipo o per nome
Exec=$name
Icon=$name
Terminal=false
Categories=Utility;FileTools;
StartupWMClass=$name
END
  cat >"$DIST/$folder/LEGGIMI.txt" <<END
Mass Move $version per Linux (x86_64)

Avvio:  ./$name        (se non parte: chmod +x $name)

Per averla nel menu delle applicazioni con la sua icona, metti il programma
in ~/.local/bin, $name.png in ~/.local/share/icons/hicolor/512x512/apps
e $name.desktop in ~/.local/share/applications.

I preset sono in ~/.config/mass-move/presets.json.
END
  tar -C "$DIST" -czf "$DIST/$folder.tar.gz" "$folder"
}

build_windows() {
  info "Windows x86_64"
  have x86_64-w64-mingw32-gcc || fail "Manca il compilatore per Windows: sudo pacman -S mingw-w64-gcc"
  have rustup || fail "Serve Rust installato con rustup per compilare per Windows"
  rustup target list --installed | grep -qx "$WIN_TARGET" || rustup target add "$WIN_TARGET"
  cargo build --release --locked --target "$WIN_TARGET"
  local folder="$name-$version-windows-x86_64"
  start_folder "$folder"
  cp "target/$WIN_TARGET/release/$name.exe" "$DIST/$folder/"
  cat >"$DIST/$folder/LEGGIMI.txt" <<END
Mass Move $version per Windows (64 bit)

Avvio: doppio clic su $name.exe. Non serve installare nulla.

Al primo avvio Windows può mostrare "Windows ha protetto il PC", perché il
programma non è firmato: clicca "Ulteriori informazioni" e poi "Esegui comunque".

I preset sono in %APPDATA%\\mass-move\\presets.json.
END
  # zip aggiungerebbe i file a un pacchetto già presente, invece di rifarlo.
  rm -f "${DIST:?}/${folder:?}.zip"
  if have zip; then
    (cd "$DIST" && zip -qr "$folder.zip" "$folder")
  elif have bsdtar; then
    (cd "$DIST" && bsdtar -a -cf "$folder.zip" "$folder")
  else
    fail "Serve zip o bsdtar per creare lo zip"
  fi
}

[[ $what == windows ]] || build_linux
[[ $what == linux ]] || build_windows

info "File in $DIST/:"
find "$DIST" -maxdepth 1 -type f -name "$name-$version-*" -exec ls -lh {} +
