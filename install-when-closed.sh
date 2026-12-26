#!/bin/bash
# Installs a finished, tested build as soon as the browser is closed, without building in its place.
# usage: install-when-closed.sh DIR [SERVO_HELPER]
# DIR is a cargo release folder: the browser, its engine (libcef.so and what belongs to it) and the Servo
# helper. Copies are made at once, so DIR may change while this waits.
set -eu
here=$(dirname "$(realpath "$0")"); from=$(realpath "$1"); servo=$(realpath "${2:-$1/browser-servo}")
cd "$here/target/release"; new=$here/target/new
open() { pgrep -f "^$here/target/release/browser" > /dev/null; }
mkdir -p "$new"
# Gecko, if it is laid out here (engines/gecko/layout.sh target/gecko): with our layer as it is now.
gecko=; [ ! -x "$here/target/gecko/browser-gecko" ] || gecko=$here/target/gecko
if [ -n "$gecko" ]; then
  rm -rf "$gecko.new"; cp -a --reflink=auto "$gecko" "$gecko.new"; "$here/engines/gecko/layout.sh" "$gecko.new"
fi
# Ladybird, if DIR's link names a version laid out here (target/ladybird-COMMIT): the link is switched to that one.
ladybird=$(realpath -q "$from/browser-ladybird" || true)
case $ladybird in "$here"/target/ladybird-*/bin/browser-ladybird) [ -x "$ladybird" ] || ladybird= ;; *) ladybird= ;; esac
engine=(libcef.so libvk_swiftshader.so libvulkan.so.1 vk_swiftshader_icd.json v8_context_snapshot.bin icudtl.dat chrome_100_percent.pak chrome_200_percent.pak resources.pak)
for f in "${engine[@]}"; do cp -L --reflink=auto "$from/$f" "$new/$f"; done
cp -rL --reflink=auto "$from/locales" "$new/"
cp --reflink=auto "$from/browser" "$new/browser"; cp --reflink=auto "$servo" "$new/browser-servo"
while open; do sleep 2; done
sleep 1
while open; do sleep 2; done
mv "$new"/locales/* locales/
for f in "${engine[@]}" browser-servo browser; do mv "$new/$f" "$f"; done
rmdir "$new/locales" "$new"
if [ -n "$gecko" ]; then
  rm -rf "$gecko"; mv "$gecko.new" "$gecko"; ln -sfn ../gecko/browser-gecko browser-gecko
fi
[ -z "$ladybird" ] || ln -sfn "../${ladybird#"$here"/target/}" browser-ladybird
echo "installed $(date '+%F %T')"
