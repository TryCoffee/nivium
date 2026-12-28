#!/bin/bash
# On the Mac: dock.sh APP: a minimised window must look in the Dock as it did on the screen, page and all, and be itself again after.
here=$(cd "$(dirname "$0")" && pwd); app=$1; [ -d "$app" ] || { echo "usage: dock.sh APP"; exit 1; }; failed=0
top=$(mktemp -d); trap 'kill $server 2>/dev/null; rm -rf "$top"' EXIT
python3 "$here/../kit/server.py" "$here/../kit/pages" "$top/log" "$top/port" > /dev/null 2>&1 < /dev/null & server=$!
for _ in $(seq 20); do [ -s "$top/port" ] && break; sleep .25; done; url=http://127.0.0.1:$(cat "$top/port")/widgets.html
# How much of the window (without its bar, whose buttons turn grey) differs, in per cent.
differ() {
  sips -s format bmp "$1" --out "$1.bmp" > /dev/null; sips -s format bmp "$2" --out "$2.bmp" > /dev/null
  python3 - "$1.bmp" "$2.bmp" <<'P'
import struct, sys
def rows(p):
    d = open(p, 'rb').read(); at, = struct.unpack_from('<I', d, 10); w, h = struct.unpack_from('<ii', d, 18); n = struct.unpack_from('<H', d, 28)[0] // 8
    line = (w * n + 3) // 4 * 4; r = [d[at + i * line:at + i * line + w * n] for i in range(abs(h))]
    return (r[::-1] if h > 0 else r), n
(a, n), (b, m) = rows(sys.argv[1]), rows(sys.argv[2])
if len(a) != len(b) or n != m: print(100); sys.exit()
a, b = a[200:], b[200:]; seen = bad = 0
for x, y in zip(a[::7], b[::7]):
    for i in range(0, min(len(x), len(y)) - 2, n * 7):
        seen += 1; bad += max(abs(x[i + k] - y[i + k]) for k in range(3)) > 40
print(round(100 * bad / seen))
P
}
for engine in Chromium Gecko; do
  k=$top/$engine; mkdir "$k"
  ENGINE=$engine KEEP=$k "$here/drive.sh" "$app" "wait 7; layers; shot @/before.png; mini; wait 1.5; layers; shot @/dock.png; unmini; wait 2; layers; shot @/after.png; quit" "$url" > "$k/said" 2>&1
  for state in dock after; do
    d=$(differ "$k/before.png" "$k/$state.png" 2> /dev/null); if [ "${d:-100}" -le 2 ]; then echo "PASS $engine: $state as before"; else echo "FAIL $engine: $state, ${d:-no picture} % differ"; failed=1; fi
  done
  # In the Dock a picture may stand in for the page; after that it must be gone.
  first=$(grep '^layers' "$k/said" | sed -n 1p); last=$(grep '^layers' "$k/said" | sed -n 3p)
  if [ -n "$first" ] && [ "$first" = "$last" ]; then echo "PASS $engine: nothing is left of it"; else echo "FAIL $engine: first '$first', in the end '$last'"; failed=1; fi
  [ -z "$SAVE" ] || { mkdir -p "$SAVE/$engine"; cp "$k"/*.png "$SAVE/$engine/"; }
done; exit $failed
