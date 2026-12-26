#!/bin/bash
# Lays out the Gecko helper: layout.sh DIR. Fetches Mozilla's own build of the engine (checked against the SHA-256 below,
# which comes from Mozilla's signed list), leaves out Firefox's interface and what we never start, and puts our layer in.
set -euo pipefail
here=$(dirname "$(realpath "$0")"); out=$(mkdir -p "$1" && realpath "$1")
VERSION=153.9.0esr
SHA256=59d3245692ab4522bac50a8fe06d55e5783f95fe0bae9416bc93b113d3d8bc99
cache=${GECKO_CACHE:-$here/../../target-pkg/gecko}; mkdir -p "$cache"; tar=$cache/firefox-$VERSION.tar.xz
[ -f "$tar" ] || curl -sSfL -o "$tar" "https://ftp.mozilla.org/pub/firefox/releases/$VERSION/linux-x86_64/en-US/firefox-$VERSION.tar.xz"
echo "$SHA256  $tar" | sha256sum -c --quiet
if [ "$(cat "$out/VERSION" 2>/dev/null)" != "$VERSION" ]; then
  rm -rf "${out:?}/engine"; mkdir "$out/engine"
  # browser/: Firefox's interface. The rest: reports to Mozilla, updates, the local AI runtime.
  tar -C "$out/engine" --strip-components=1 -xJf "$tar" --exclude=firefox/browser --exclude='firefox/*.sig' --exclude=firefox/distribution \
    --exclude=firefox/crash{helper,reporter} --exclude=firefox/{pingsender,updater,updater.ini,update-settings.ini,icons,removed-files,precomplete,libonnxruntime.so,application.ini}
  # The licences of the engine (MPL-2.0) and of all it is made of, from its own page about them.
  python3 -I - "$out" <<'PY'
import struct, sys, zlib
out = sys.argv[1]
# A zip file, but with its list of files at the beginning: Python's own module refuses it.
data = open(f"{out}/engine/omni.ja", "rb").read()
end = data.rindex(b"PK\5\6"); count, size, start = struct.unpack("<HII", data[end + 10:end + 20]); at = start
for _ in range(count):
    how, packed, full, name, extra, comment, place = *struct.unpack("<H", data[at + 10:at + 12]), *struct.unpack("<II", data[at + 20:at + 28]), *struct.unpack("<HHH", data[at + 28:at + 34]), *struct.unpack("<I", data[at + 42:at + 46])
    if data[at + 46:at + 46 + name].decode() == "chrome/toolkit/content/global/license.html":
        body = place + 30 + sum(struct.unpack("<HH", data[place + 26:place + 30]))
        page = data[body:body + packed]
        open(f"{out}/LICENSES.html", "wb").write(zlib.decompress(page, -15) if how == 8 else page)
        break
    at += 46 + name + extra + comment
else:
    sys.exit("the engine's licences were not found")
PY
  echo $VERSION > "$out/VERSION"
fi
rm -rf "$out/engine/nivium"; cp -r "$here/app" "$out/engine/nivium"
cp "$here/../../ui/src/chromium/hide.js" "$out/engine/nivium/content/"
cp "$here/browser-gecko" "$out/browser-gecko"
