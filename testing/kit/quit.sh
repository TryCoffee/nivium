#!/bin/bash
# How long quitting takes (Ctrl+Q until the process is gone), and whether Chromium ended by itself.
. "$(dirname "$(realpath "$0")")/lib.sh"; serve; trap unserve EXIT
for c in ${CONFIGS:-plain plain servo gecko}; do
  rm -rf "$WORK/data-t"; go t $c "wait 100" $U/ok.js   # the first start makes the profile
  ( # The window's own note that it is closing marks the moment.
    for i in $(seq 1500); do grep -q closing "$WORK/data-t/browser/lock" 2>/dev/null || break; sleep .02; done
    for i in $(seq 1500); do [ "$(cat "$WORK/data-t/browser/lock" 2>/dev/null)" = closing ] && break; sleep .01; done
    s=$(date +%s%N); m=$(left t | while read -r p; do tr '\0' ' ' < /proc/$p/cmdline 2>/dev/null | grep -q -- "^$B http" && echo "$p"; done)
    while [ -n "$m" ] && [ -d "/proc/$m" ]; do sleep .01; done
    echo "$c: $(( ($(date +%s%N) - s) / 1000000 )) ms" ) &
  go t $c "wait 5000; ctrl 16; wait 9500" $U/trackers.html; wait $!
  grep -aq 'did not shut down' "$WORK/run.app.log" && echo "   Chromium did not end by itself"
done
exit 0
