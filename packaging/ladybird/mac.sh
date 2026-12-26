#!/bin/bash
# On a Mac: lays out what Nivium.app ships of Ladybird, from a finished build of the fork.
#   usage: packaging/ladybird/mac.sh SOURCE [OUT]    (default target-pkg/ladybird/mac; packaging/macos/bundle.sh takes it from there)
# The build before: Meta/ladybird.py build in SOURCE, target browser-ladybird. docs/DEVELOPMENT.md has the details.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
src=$(cd "$1" && pwd)
out=${2:-$here/../../target-pkg/ladybird/mac}
work=$(mktemp -d); trap 'rm -rf "$work"' EXIT
rm -rf "$out"; mkdir -p "$out"; out=$(cd "$out" && pwd)
cd "$src"
python3 Meta/generate-licenses.py --source-dir "$src" --vcpkg-installed-dir Build/release/vcpkg_installed \
    --vcpkg-triplet arm64-osx-dynamic --vcpkg-root Build/vcpkg-release --third-party-sources "$out/ladybird-third-party-sources-macos.tar"
cp Build/release/LICENSES.txt "$out/"
cmake --install Build/release --prefix "$work" --component ladybird_Runtime > "$work/log" 2>&1 || { tail "$work/log"; exit 1; }
app=$out/Ladybird.app
cp -R "$work/bundle/Ladybird.app" "$app"
# Its own libraries come beside the app, not in it.
for library in "$work"/lib/*.0.dylib; do cp -RL "$library" "$app/Contents/lib/$(basename "$library")"; done
rm -f "$app"/Contents/lib/liblagom-*.0.1.0.dylib
# Ladybird's own window and its driver are not shipped: the browser starts only its helper.
rm "$app/Contents/MacOS/ladybird" "$app/Contents/MacOS/ladybird-driver"
plist=$app/Contents/Info.plist
/usr/libexec/PlistBuddy -c 'Set :CFBundleExecutable browser-ladybird' -c 'Set :CFBundleIdentifier org.nivium.Nivium.ladybird' \
    -c 'Delete :CFBundleURLTypes' -c 'Delete :CFBundleDocumentTypes' -c 'Add :LSUIElement bool true' "$plist"
find "$app" -type f \( -name '*.dylib' -o -path '*/MacOS/*' \) | while read -r binary; do
    strip -x "$binary" 2> /dev/null
    codesign -s - --force "$binary" 2> /dev/null
done
printf '#!/bin/sh\nexec "$(dirname "$0")/Ladybird.app/Contents/MacOS/browser-ladybird" "$@"\n' > "$out/browser-ladybird"
chmod +x "$out/browser-ladybird"
# Nothing may point to a place on this computer, or to a library that is not there.
find "$app" -type f \( -name '*.dylib' -o -path '*/MacOS/*' \) -exec otool -L {} \; | sed -n 's/^\t\([^ ]*\) .*/\1/p' | sort -u | while read -r library; do
    case $library in
        /usr/lib/* | /System/*) ;;
        @*) [ -e "$app/Contents/lib/${library##*/}" ] || find "$app/Contents/PlugIns" -name "${library##*/}" | grep -q . || echo "$library" ;;
        *) echo "$library" ;;
    esac
done > "$work/missing"
[ ! -s "$work/missing" ] || { echo "not in the app:" >&2; cat "$work/missing" >&2; exit 1; }
du -sh "$app"
