#!/bin/bash
# Installs a finished, tested build as soon as the browser is closed, without building in its place.
# usage: install-when-closed.sh DIR [SOURCE]
# DIR is a cargo release folder: the browser and its engine (libcef.so and what belongs to it). Copies are made at
# once, so DIR may change while this waits. SOURCE is the checkout it was built from, if that is another one (a worktree):
# our Gecko layer comes from there.
set -eu
here=$(dirname "$(realpath "$0")"); from=$(realpath "$1"); source=$(realpath "${2:-$here}")
cd "$here/target/release"; new=$here/target/new
# Until every process of it is gone. Wakes at once: whoever closes the browser may open it again within a second.
closed() { while pidwait -f "^$here/target/release/browser" > /dev/null; do :; done; }
mkdir -p "$new"
# Gecko, if it is laid out here (engines/gecko/layout.sh target/gecko): with our layer as it is now.
gecko=; [ ! -x "$here/target/gecko/browser-gecko" ] || gecko=$here/target/gecko
if [ -n "$gecko" ]; then
  rm -rf "$gecko.new"; cp -a --reflink=auto "$gecko" "$gecko.new"; "$source/engines/gecko/layout.sh" "$gecko.new"
fi
# Ladybird, if DIR's link names a version laid out here (target/ladybird-COMMIT): the link is switched to that one.
ladybird=$(realpath -q "$from/browser-ladybird" || true)
case $ladybird in "$here"/target/ladybird-*/bin/browser-ladybird) [ -x "$ladybird" ] || ladybird= ;; *) ladybird= ;; esac
engine=(libcef.so libvk_swiftshader.so libvulkan.so.1 vk_swiftshader_icd.json v8_context_snapshot.bin icudtl.dat chrome_100_percent.pak chrome_200_percent.pak resources.pak)
for f in "${engine[@]}"; do cp -L --reflink=auto "$from/$f" "$new/$f"; done
cp -rL --reflink=auto "$from/locales" "$new/"
cp --reflink=auto "$from/browser" "$from/browser-chromium" "$new/"
closed
mv "$new"/locales/* locales/
for f in "${engine[@]}" browser-chromium browser; do mv "$new/$f" "$f"; done
if [ -n "$gecko" ]; then
  rm -rf "$gecko.old"; mv "$gecko" "$gecko.old"; mv "$gecko.new" "$gecko"; ln -sfn ../gecko/browser-gecko browser-gecko
fi
[ -z "$ladybird" ] || ln -sfn "../${ladybird#"$here"/target/}" browser-ladybird
rm -rf "${gecko:+$gecko.old}" "$new"
echo "installed $(date '+%F %T')"
