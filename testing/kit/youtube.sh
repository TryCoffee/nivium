#!/bin/bash
# What ads YouTube's player is given, with and without our scripts: the tabs' titles in $WORK/sheet.png
# ("PL - SL - PA -": none). Needs the network. usage: [WORK=dir] [B=browser] youtube.sh [VIDEO...]
. "$(dirname "$(realpath "$0")")/lib.sh"; [ $# = 0 ] && set -- kJQP7kiw5Fk 9bZkp7q19f0; shots=()
config off 'block_trackers = false\n'; rm -rf "$WORK"/data-y*
[ -d "$WORK/filters" ] || { go y0 plain "wait 22000" https://example.com; cp -r "$WORK/data-y0/browser/filters" "$WORK/"; }
for id in "$@"; do for c in off plain; do
  mkdir -p "$WORK/data-y$c/browser"; cp -r "$WORK/filters" "$WORK/data-y$c/browser/"
  go y$c $c "wait 16000; shot @/y-$c-$id.raw" "https://www.youtube.com/watch?v=$id" --load-extension="$K/youtube"; shots+=("y-$c-$id")
done; done
sheet 1280 "${shots[@]}"
