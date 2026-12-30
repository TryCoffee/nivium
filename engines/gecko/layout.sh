#!/bin/bash
# Lays out the Gecko helper: layout.sh DIR. Fetches Mozilla's own build of the engine (checked against the SHA-256 below,
# which comes from Mozilla's signed list), leaves out Firefox's interface and what we never start, and puts our layer in.
set -euo pipefail
here=$(dirname "$(realpath "$0")"); out=$(mkdir -p "$1" && realpath "$1")
VERSION=153.9.0esr
SHA256=59d3245692ab4522bac50a8fe06d55e5783f95fe0bae9416bc93b113d3d8bc99
. "$here/parts.sh"
cache=${GECKO_CACHE:-$here/../../target-pkg/gecko}; mkdir -p "$cache"; tar=$cache/firefox-$VERSION.tar.xz
[ -f "$tar" ] || curl -sSfL -o "$tar" "https://ftp.mozilla.org/pub/firefox/releases/$VERSION/linux-x86_64/en-US/firefox-$VERSION.tar.xz"
echo "$SHA256  $tar" | sha256sum -c --quiet
if [ "$(cat "$out/VERSION" 2>/dev/null)" != "$VERSION" ] || [ ! -d "$out/parts/tools" ]; then
  rm -rf "${out:?}/engine"; mkdir "$out/engine"
  # browser/: Firefox's interface. The rest: reports to Mozilla, updates, the local AI runtime.
  tar -C "$out/engine" --strip-components=1 -xJf "$tar" --exclude='firefox/browser/[!o]*' --exclude='firefox/*.sig' --exclude=firefox/distribution \
    --exclude=firefox/crash{helper,reporter} --exclude=firefox/{pingsender,updater,updater.ini,update-settings.ini,icons,removed-files,precomplete,libonnxruntime.so,application.ini}
  parts "$out/engine" "$out"
  rm -rf "${out:?}/engine/browser"
  echo $VERSION > "$out/VERSION"
fi
rm -rf "$out/engine/nivium"; cp -r "$here/app" "$out/engine/nivium"
cp -r "$out/parts" "$out/engine/nivium/content/firefox"
mv "$out/engine/nivium/content/firefox/tools" "$out/engine/nivium/tools"; mv "$out/engine/nivium/tools/tools.js" "$out/engine/nivium/defaults/preferences/"
mkdir "$out/engine/nivium/defaults/settings"; mv "$out/engine/nivium/content/firefox/blocked" "$out/engine/nivium/defaults/settings/blocklists"
cp "$here/../../ui/src/chromium/"{hide,logins,parts}.js "$out/engine/nivium/content/"
cp "$here/system/linux.js" "$out/engine/nivium/defaults/preferences/system.js"
number "$out/engine/nivium" $VERSION
cp "$here/browser-gecko" "$out/browser-gecko"
