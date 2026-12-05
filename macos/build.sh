#!/usr/bin/env bash
# Builds the macOS app as a universal binary, runs the shared checks, and packages it.
#   macos/build.sh <version> <out-dir>
# Produces <out-dir>/RedStringNews-macos-universal.dmg.
# Signs and notarizes when MACOS_CERTIFICATE, MACOS_CERTIFICATE_PASSWORD, APPLE_ID,
# APPLE_TEAM_ID and APPLE_APP_PASSWORD are set; otherwise the app is ad-hoc signed.
set -euo pipefail

version="${1:?version}"
out="$(cd "$(dirname "${2:?out dir}")" && pwd)/$(basename "$2")"
here="$(cd "$(dirname "$0")" && pwd)"
cd "$here"
mkdir -p "$out"

bash sync-shared.sh
swift run -c release Checks
# One build per architecture, joined with lipo: a single two-arch `swift build` goes
# through Xcode's build system, which rejects the package's Swift 5 language mode.
for arch in arm64 x86_64; do
  swift build -c release --arch "$arch" --product RedStringNews
done
arm="$(swift build -c release --arch arm64 --show-bin-path)"
intel="$(swift build -c release --arch x86_64 --show-bin-path)"

stage="$(mktemp -d)"
app="$stage/Red String News.app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
lipo -create "$arm/RedStringNews" "$intel/RedStringNews" -output "$app/Contents/MacOS/RedStringNews"
# The shared files the app loads at run time.
mkdir -p "$app/Contents/Resources/shared"
cp -R ../shared/design ../shared/strings ../shared/prompts ../shared/fixtures ../shared/ontology ../shared/patterns ../shared/breakers "$app/Contents/Resources/shared/"
cp -R Resources/assets "$app/Contents/Resources/assets"
# Bundled OFL fonts (registered at start-up), with their licences and SOURCES.md.
cp -R Resources/fonts "$app/Contents/Resources/fonts"
short="${version%%-*}"
sed -e "s/__VERSION__/${short}/g" Resources/Info.plist > "$app/Contents/Info.plist"

# Icon from the Windows icon art.
iconset="$stage/AppIcon.iconset"
mkdir -p "$iconset"
for s in 16 32 64 128 256 512; do
  sips -z $s $s Resources/icon-1024.png --out "$iconset/icon_${s}x${s}.png" >/dev/null
  sips -z $((s*2)) $((s*2)) Resources/icon-1024.png --out "$iconset/icon_${s}x${s}@2x.png" >/dev/null
done
iconutil -c icns "$iconset" -o "$app/Contents/Resources/AppIcon.icns"

if [ -n "${MACOS_CERTIFICATE:-}" ]; then
  keychain="$stage/build.keychain"
  echo "$MACOS_CERTIFICATE" | base64 --decode > "$stage/cert.p12"
  security create-keychain -p build "$keychain"
  security default-keychain -s "$keychain"
  security unlock-keychain -p build "$keychain"
  security import "$stage/cert.p12" -k "$keychain" -P "$MACOS_CERTIFICATE_PASSWORD" -T /usr/bin/codesign
  security set-key-partition-list -S apple-tool:,apple: -s -k build "$keychain"
  identity="$(security find-identity -v -p codesigning "$keychain" | awk -F'"' '/Developer ID Application/ {print $2; exit}')"
  codesign --force --options runtime --timestamp --entitlements Resources/RedStringNews.entitlements -s "$identity" "$app"
else
  codesign --force --deep -s - "$app"
fi

dmg="$out/RedStringNews-macos-universal.dmg"
# The disk image holds the app and a link to /Applications, staged in one folder.
image="$stage/image"
mkdir -p "$image"
mv "$app" "$image/"
app="$image/$(basename "$app")"
ln -s /Applications "$image/Applications"

# hdiutil can hang on CI runners; give each try ten minutes and try up to three times.
made=""
for try in 1 2 3; do
  rm -f "$dmg"
  if perl -e 'alarm 600; exec @ARGV' hdiutil create -volname "Red String News" -srcfolder "$image" -ov -format UDZO "$dmg"; then
    made=1
    break
  fi
  echo "hdiutil try $try did not finish; trying again" >&2
  hdiutil info >&2 || true
  sleep 10
done
[ -n "$made" ] || { echo "could not make the disk image" >&2; exit 1; }

if [ -n "${APPLE_ID:-}" ] && [ -n "${MACOS_CERTIFICATE:-}" ]; then
  xcrun notarytool submit "$dmg" --apple-id "$APPLE_ID" --team-id "$APPLE_TEAM_ID" --password "$APPLE_APP_PASSWORD" --wait
  xcrun stapler staple "$dmg"
fi

rm -rf "$stage"
ls -la "$out"
