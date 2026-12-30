#!/bin/bash
# layout.sh for macOS, to be run there: layout-mac.sh DIR. Gecko.app is Mozilla's own build for Apple's chips, without
# Firefox's interface and what we never start, with our layer in it.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd -P); mkdir -p "$1"; out=$(cd "$1" && pwd -P)
VERSION=153.9.0esr
SHA256=123e1a3c0da93281fb1e79d68102055861591c7ba05c1ee7322711aa16ef9b6e
. "$here/parts.sh"
cache=${GECKO_CACHE:-$here/../../target-pkg/gecko}; mkdir -p "$cache"; dmg=$cache/firefox-$VERSION.dmg
[ -f "$dmg" ] || curl -sSfL -o "$dmg" "https://ftp.mozilla.org/pub/firefox/releases/$VERSION/mac/en-US/Firefox%20$VERSION.dmg"
echo "$SHA256  $dmg" | shasum -a 256 -c - > /dev/null
app=$out/Gecko.app
if [ "$(cat "$out/VERSION" 2>/dev/null)" != "$VERSION" ] || [ ! -d "$out/parts/tools" ]; then
  rm -rf "${app:?}"; mount=$(mktemp -d)
  hdiutil attach -quiet -nobrowse -readonly -mountpoint "$mount" "$dmg"
  ditto --arch arm64 "$mount/Firefox.app" "$app"
  hdiutil detach -quiet "$mount"; rmdir "$mount"
  parts "$app/Contents/Resources" "$out"
  cd "$app/Contents"
  # browser/: Firefox's interface. The rest: reports to Mozilla, updates, the local AI runtime, Mozilla's signature.
  rm -rf Resources/{browser,distribution,application.ini,updater.ini,removed-files,precomplete,firefox.icns,document.icns,Assets.car} Resources/*.sig \
    MacOS/{crashreporter.app,updater.app,crashhelper,pingsender,nmhproxy,libonnxruntime.dylib} Library _CodeSignature CodeResources embedded.provisionprofile
  # It is a part of Nivium: no icon in the Dock, no files or addresses to open, no name of Firefox's.
  for key in CFBundleDocumentTypes CFBundleURLTypes UTExportedTypeDeclarations UTImportedTypeDeclarations NSUserActivityTypes SMPrivilegedExecutables CFBundleIconFile CFBundleIconName NSAppleScriptEnabled CFBundleSignature MozillaDeveloperRepoPath MozillaDeveloperObjPath; do
    /usr/libexec/PlistBuddy -c "Delete :$key" Info.plist 2>/dev/null || true
  done
  plutil -replace LSUIElement -bool true Info.plist
  plutil -replace CFBundleIdentifier -string org.nivium.Nivium.gecko Info.plist
  plutil -replace CFBundleName -string "Nivium (Gecko)" Info.plist
  echo "$VERSION" > "$out/VERSION"
fi
layer=$app/Contents/Resources/nivium
rm -rf "$layer"; cp -R "$here/app" "$layer"
cp -R "$out/parts" "$layer/content/firefox"
mv "$layer/content/firefox/tools" "$layer/tools"; mv "$layer/tools/tools.js" "$layer/defaults/preferences/"
mkdir "$layer/defaults/settings"; mv "$layer/content/firefox/blocked" "$layer/defaults/settings/blocklists"
cp "$here/../../ui/src/chromium/"{hide,logins,parts}.js "$layer/content/"
cp "$here/system/mac.js" "$layer/defaults/preferences/system.js"
number "$layer" $VERSION
cp "$here/browser-gecko-mac" "$out/browser-gecko"
