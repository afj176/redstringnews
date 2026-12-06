#!/usr/bin/env bash
# Builds the Linux app, runs the shared checks, and packages it.
#   linux/build.sh <version> <out-dir>
# Produces in <out-dir>:
#   RedStringNews-linux-x86_64.AppImage
#   RedStringNews-linux-amd64.deb
#   RedStringNews-linux-x86_64.tar.gz
# Needs: cargo, GTK 4 development files, sqlite3 development files, curl.
set -euo pipefail

version="${1:?version}"
out="$(realpath -m "${2:?out dir}")"
here="$(cd "$(dirname "$0")" && pwd)"
cd "$here"
mkdir -p "$out"

if [ -n "${CI:-}" ] && ! pkg-config --exists gtk4; then
  sudo apt-get update -q
  sudo apt-get install -y -q libgtk-4-dev libsqlite3-dev libssl-dev libpam0g-dev libsecret-1-dev pkg-config file desktop-file-utils tesseract-ocr tesseract-ocr-eng ffmpeg poppler-utils
fi

# Cargo versions must be semver; a check build like 0.0.0-check is fine.
sed -i "0,/^version = .*/s//version = \"${version}\"/" redstring/Cargo.toml

cargo build --release --locked 2>/dev/null || cargo build --release
cargo run --release -p checks

stage="$(mktemp -d)"
app="$stage/RedStringNews"
mkdir -p "$app/usr/bin" "$app/usr/share/applications" "$app/usr/share/icons/hicolor/256x256/apps" "$app/usr/share/redstringnews"
install -m755 target/release/redstringnews "$app/usr/bin/redstringnews"
install -m644 packaging/redstringnews.desktop "$app/usr/share/applications/redstringnews.desktop"
install -m644 packaging/redstringnews.png "$app/usr/share/icons/hicolor/256x256/apps/redstringnews.png"
cp -r ../shared/atlas ../shared/design ../shared/strings ../shared/prompts ../shared/ontology ../shared/patterns ../shared/breakers ../shared/lenses ../shared/packs ../shared/harvest ../shared/guide ../shared/stories ../shared/fixtures "$app/usr/share/redstringnews/"
cp -r assets "$app/usr/share/redstringnews/"

# tar.gz: the same tree, runnable in place.
tar -C "$stage" -czf "$out/RedStringNews-linux-x86_64.tar.gz" RedStringNews

# .deb
deb="$stage/deb"
mkdir -p "$deb/DEBIAN"
cp -r "$app/usr" "$deb/usr"
# Unlocking checks the user's own password through PAM, like a screen locker.
mkdir -p "$deb/etc/pam.d"
install -m644 packaging/pam.d/redstringnews "$deb/etc/pam.d/redstringnews"
debver="${version//-/~}"
cat > "$deb/DEBIAN/control" <<EOF
Package: redstringnews
Version: ${debver}
Section: news
Priority: optional
Architecture: amd64
Depends: libgtk-4-1 (>= 4.14), libssl3 | libssl3t64, libpam0g, tesseract-ocr, tesseract-ocr-eng, ffmpeg, poppler-utils
Recommends: gnome-keyring | kwalletmanager
Maintainer: Red String News
Description: An investigative newsroom that runs on your own computer
 Watches the wire, follows leads into public records, and drafts stories
 where every claim cites its source. Language models run locally.
EOF
dpkg-deb --build --root-owner-group "$deb" "$out/RedStringNews-linux-amd64.deb"

# AppImage, bundling GTK so it runs on other distributions.
tools="$stage/tools"
mkdir -p "$tools"
curl -sSfL -o "$tools/linuxdeploy" https://github.com/linuxdeploy/linuxdeploy/releases/download/continuous/linuxdeploy-x86_64.AppImage
curl -sSfL -o "$tools/linuxdeploy-plugin-gtk.sh" https://raw.githubusercontent.com/linuxdeploy/linuxdeploy-plugin-gtk/master/linuxdeploy-plugin-gtk.sh
chmod +x "$tools/linuxdeploy" "$tools/linuxdeploy-plugin-gtk.sh"
# Windows has text recognition and audio conversion built in; the AppImage carries the
# Linux tools that do the same (Tesseract with English, ffmpeg, pdftoppm) and puts them first
# on PATH when it starts.
mkdir -p "$app/apprun-hooks" "$app/usr/share/tessdata"
cat > "$app/apprun-hooks/redstringnews-tools.sh" <<'HOOK'
export PATH="$APPDIR/usr/bin:$PATH"
export TESSDATA_PREFIX="$APPDIR/usr/share/tessdata"
HOOK
eng="$(find /usr/share -name eng.traineddata -path '*tessdata*' | head -n1)"
cp "$eng" "$app/usr/share/tessdata/"
[ -f "$(dirname "$eng")/osd.traineddata" ] && cp "$(dirname "$eng")/osd.traineddata" "$app/usr/share/tessdata/"
bundle=()
for exe in tesseract ffmpeg pdftoppm; do
  bundle+=(--executable "$(command -v "$exe")")
done
export PATH="$tools:$PATH" DEPLOY_GTK_VERSION=4 APPIMAGE_EXTRACT_AND_RUN=1 LDAI_OUTPUT="$out/RedStringNews-linux-x86_64.AppImage"
linuxdeploy --appdir "$app" --plugin gtk --output appimage "${bundle[@]}" \
  --desktop-file "$app/usr/share/applications/redstringnews.desktop" \
  --icon-file "$app/usr/share/icons/hicolor/256x256/apps/redstringnews.png"

rm -rf "$stage"
ls -la "$out"
