#!/bin/bash
# On the Mac: [ENGINE=Gecko] [KEEP=dir] [WAIT=s] [BIN=dir with stand-ins, for "open" say] drive.sh APP "steps" [ADDRESS]. Runs a copy of the app with a profile of its own, not in
# front, does the steps (drive.m) and prints what it says. Pictures lie in $KEEP.
here=$(cd "$(dirname "$0")" && pwd); [ -d "$1" ] || { echo "usage: drive.sh APP STEPS [ADDRESS]"; exit 1; }; app=$(cd "$1" && pwd)
keep=${KEEP:-$(mktemp -d)}; mkdir -p "$keep/home/.config/browser"; cd "$keep" || exit 1
[ drive.dylib -nt "$here/drive.m" ] || { clang -fobjc-arc -O1 -dynamiclib -framework AppKit -framework QuartzCore -o drive.dylib "$here/drive.m" && codesign -s - -f drive.dylib 2>/dev/null; } || exit 1
[ -f home/.config/browser/settings.toml ] || printf 'check_updates = false\nhttps_only = false\ndefault_engine = "%s"\n%s\n' "${ENGINE:-Chromium}" "$SETTINGS" > home/.config/browser/settings.toml
: > out; rm -f *.png *.want camera.ready camera.stop
# The camera: Terminal has the user's leave to take pictures of windows, this script (over SSH) has not.
case $2 in *shot*)
  printf '#!/bin/sh\ncd "%s"; touch camera.ready; for _ in $(seq 1200); do [ -f camera.stop ] && break; for w in *.want; do [ -f "$w" ] || continue; screencapture -x -o -l"$(cat "$w")" "${w%%.want}"; rm "$w"; done; sleep .05; done; rm -f camera.stop; exit 0\n' "$keep" > camera.command
  chmod +x camera.command; open -g -a Terminal camera.command; for _ in $(seq 160); do [ -f camera.ready ] && break; sleep .25; done; [ -z "$READY" ] || eval "$READY";;
esac
open -n -g --env HOME="$keep/home" --env PATH="${BIN:+$BIN:}/usr/bin:/bin:/usr/sbin:/sbin" --env DYLD_INSERT_LIBRARIES="$keep/drive.dylib" --env DRIVE="${2//@/$keep}" --stderr "$keep/err" --stdout "$keep/out" "$app" --args $3
for _ in $(seq $((${WAIT:-40} * 4))); do sleep .25; grep -q '^done' out && break; done
p=$(sed -n 's/^pid //p' out); sleep 1.5; [ -z "$p" ] || ! kill -0 "$p" 2>/dev/null || { kill "$p"; echo "(it was still running)"; }
touch camera.stop; cat out; grep -a panicked -A3 err
