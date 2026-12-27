#!/bin/sh
# Lays out "Nivium.app" from a release build: the program, Chromium's framework and the helper
# apps CEF starts it as. Not signed for other computers (an ad-hoc signature).
#   usage: packaging/macos/bundle.sh [OUTPUT_FOLDER]     (after cargo build --release -p browser)
set -e
repo=$(cd "$(dirname "$0")/../.." && pwd)
out=${1:-$repo/dist}
bin=$repo/target/release/browser
# Our own build of the engine if it is there (H.264, protection from fingerprinting: engines/cef), else the
# official one that the cef crate has downloaded.
fw="$repo/cef/own/Chromium Embedded Framework.framework"
[ -d "$fw" ] || fw=$(find "$repo/cef" "$repo/ui/cef" "$repo/target" -type d -name "Chromium Embedded Framework.framework" 2>/dev/null | head -1)
[ -x "$bin" ] && [ -n "$fw" ] || { echo "build first: cargo build --release -p browser" >&2; exit 1; }
version=$(sed -n 's/^version = "\(.*\)"/\1/p' "$repo/ui/Cargo.toml" | head -1)
app="$out/Nivium.app"
rm -rf "$app"
plist() {   # FOLDER EXECUTABLE IDENTIFIER MORE
    cat > "$1/Contents/Info.plist" <<P
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>CFBundleExecutable</key><string>$2</string>
<key>CFBundleIdentifier</key><string>$3</string>
<key>CFBundleName</key><string>$2</string>
<key>CFBundlePackageType</key><string>APPL</string>
<key>CFBundleShortVersionString</key><string>$version</string>
<key>NSHighResolutionCapable</key><true/>
<key>LSMinimumSystemVersion</key><string>14.0</string>
<key>LSEnvironment</key><dict><key>MallocNanoZone</key><string>0</string></dict>
$4
</dict></plist>
P
}
mkdir -p "$app/Contents/MacOS" "$app/Contents/Frameworks" "$app/Contents/Resources"
# Without its debug information, as it is there six times.
work=$(mktemp -d); trap 'rm -rf "$work"' EXIT
strip -S -x -o "$work/browser" "$bin"; bin=$work/browser
cp "$bin" "$app/Contents/MacOS/Nivium"
# docs/images/icon.svg on Apple's grid (824 of 1024 pixels), made with iconutil from 128 pixels up: macOS puts
# smaller pictures of its own on a grey plate, and scales these well.
cp "$repo/packaging/macos/icon.icns" "$app/Contents/Resources/icon.icns"
# Without these texts macOS ends a program that reaches for the camera, the microphone or Bluetooth (passkeys on a phone).
# They count for the engines' processes, too.
uses=""
for u in Camera Microphone BluetoothAlways; do
    uses+="<key>NS${u}UsageDescription</key><string>Websites that you allow it in Nivium can then use it.</string>"
done
plist "$app" "Nivium" org.nivium.Nivium "<key>CFBundleIconFile</key><string>icon</string>$uses"
cp -R "$fw" "$app/Contents/Frameworks/"
for h in "Helper" "Helper (GPU)" "Helper (Renderer)" "Helper (Plugin)" "Helper (Alerts)"; do
    helper="$app/Contents/Frameworks/Nivium $h.app"
    mkdir -p "$helper/Contents/MacOS"
    cp "$bin" "$helper/Contents/MacOS/Nivium $h"
    plist "$helper" "Nivium $h" org.nivium.Nivium.helper "<key>LSUIElement</key><string>1</string>"
done
# The other engines, each a program of its own: Gecko (engines/gecko/layout-mac.sh) and Ladybird
# (packaging/ladybird/mac.sh), if they are there.
helpers="$app/Contents/Helpers"; licenses="$app/Contents/Resources/licenses"; mkdir -p "$helpers" "$licenses"
cp "$repo/LICENSE" "$licenses/Nivium.txt"
(cd "$repo" && python3 packaging/rust-licenses.py aarch64-apple-darwin) > "$licenses/Rust.txt"
[ ! -f "$repo/cef/own/CREDITS.html" ] || { cp "$repo/cef/own/LICENSE.txt" "$licenses/CEF.txt"; cp "$repo/cef/own/CREDITS.html" "$licenses/Chromium.html"; }
if [ -d "$repo/target-pkg/gecko/mac" ]; then
    cp -R "$repo/target-pkg/gecko/mac/Gecko.app" "$repo/target-pkg/gecko/mac/browser-gecko" "$helpers/"
    cp "$repo/target-pkg/gecko/mac/LICENSES.html" "$licenses/Gecko.html"
    sed -e "s/@VERSION@/$(cat "$repo/target-pkg/gecko/mac/VERSION")/g" -e 's/GECKO-LICENSES.html/Gecko.html/' \
        -e 's|lib/nivium/gecko/engine/nivium|Helpers/Gecko.app/Contents/Resources/nivium|' "$repo/engines/gecko/SOURCE.txt" > "$licenses/Gecko-source.txt"
fi
if [ -d "$repo/target-pkg/ladybird/mac" ]; then
    cp -R "$repo/target-pkg/ladybird/mac/Ladybird.app" "$repo/target-pkg/ladybird/mac/browser-ladybird" "$helpers/"
    cp "$repo/target-pkg/ladybird/mac/LICENSES.txt" "$licenses/Ladybird.txt"
fi
# Programs name the folders they were compiled in, for messages about failures: whose computer that was is nobody's
# business. As many x as the name has letters, so nothing in the files moves.
grep -rlaF "$HOME/" "$app" | while read -r file; do
    LC_ALL=C perl -pi -e 'BEGIN { ($as = $ENV{HOME}) =~ s#([^/]+)$#"x" x length($1)#e } s#\Q$ENV{HOME}\E/#$as/#g' "$file"
    # A changed file needs a new signature. Those in Ladybird.app/Contents/lib get it only here; an app's main program
    # cannot be signed before what is in the app, and is below.
    case $(file -b "$file") in Mach-O*) codesign -s - --force --preserve-metadata=identifier,entitlements,flags "$file" 2> /dev/null || true ;; esac
done
! grep -rqaF "$HOME/" "$app" || { echo "the builder's folder is still named in it" >&2; exit 1; }
codesign -s - --force --deep "$app"
# The system ends a program with a wrong signature at once, or as soon as it needs that library.
find "$app" -type f \( -perm -u+x -o -name '*.dylib' \) | while read -r file; do
    case $(file -b "$file") in Mach-O*) codesign --verify "$file" 2> /dev/null || echo "$file" ;; esac
done > "$work/unsigned"
[ ! -s "$work/unsigned" ] || { echo "wrong signature:" >&2; cat "$work/unsigned" >&2; exit 1; }
echo "$app"
