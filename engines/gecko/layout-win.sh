#!/bin/bash
# layout.sh for Windows, to be run on Linux (needs 7z): layout-win.sh DIR. The programs in it are Mozilla's own, unchanged and
# with Mozilla's signature: Widevine asks for that. Without Firefox's interface and what we never start; with our layer.
# There is no script that starts it: `gecko` in ../../ui/src/remote.rs.
set -euo pipefail
here=$(dirname "$(realpath "$0")"); out=$(mkdir -p "$1" && realpath "$1")
VERSION=153.9.0esr
SHA256=7d63bd167a5bd61fb3a2b3ce2e49f56c6f56a1a28472bb4284d63bfbefa002c0
. "$here/parts.sh"
cache=${GECKO_CACHE:-$here/../../target-pkg/gecko}; mkdir -p "$cache"; setup=$cache/firefox-$VERSION.exe
[ -f "$setup" ] || curl -sSfL -o "$setup" "https://ftp.mozilla.org/pub/firefox/releases/$VERSION/win64/en-US/Firefox%20Setup%20$VERSION.exe"
echo "$SHA256  $setup" | sha256sum -c --quiet
if [ "$(cat "$out/VERSION" 2>/dev/null)" != "$VERSION" ] || [ ! -d "$out/parts/tools" ]; then
  rm -rf "${out:?}/engine" "${out:?}/setup"; mkdir "$out/setup"
  7z x -y -bso0 -bsp0 -o"$out/setup" "$setup" core
  mv "$out/setup/core" "$out/engine"; rmdir "$out/setup"
  parts "$out/engine" "$out"
  # browser/: Firefox's interface. The rest: reports to Mozilla, updates, a service, what sets Firefox up as the
  # user's browser, the local AI runtime.
  (cd "$out/engine" && rm -r browser uninstall desktop-launcher installation_dir_layout crash{helper,reporter}.exe mozwer.dll pingsender.exe updater.exe updater.ini update-settings.ini \
    maintenanceservice{,_installer}.exe default-browser-agent.exe notificationserver.dll nmhproxy.exe private_browsing.{exe,VisualElementsManifest.xml} firefox.VisualElementsManifest.xml \
    onnxruntime.dll mozinference.dll wmfclearkey.dll removed-files precomplete application.ini)
  echo $VERSION > "$out/VERSION"
fi
rm -rf "$out/engine/nivium"; cp -r "$here/app" "$out/engine/nivium"
cp -r "$out/parts" "$out/engine/nivium/content/firefox"
mv "$out/engine/nivium/content/firefox/tools" "$out/engine/nivium/tools"; mv "$out/engine/nivium/tools/tools.js" "$out/engine/nivium/defaults/preferences/"
mkdir "$out/engine/nivium/defaults/settings"; mv "$out/engine/nivium/content/firefox/blocked" "$out/engine/nivium/defaults/settings/blocklists"
cp "$here/../../ui/src/chromium/"{hide,logins,parts}.js "$out/engine/nivium/content/"
cp "$here/system/win.js" "$out/engine/nivium/defaults/preferences/system.js"
number "$out/engine/nivium" $VERSION
