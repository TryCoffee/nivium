#!/bin/bash
# On the Mac: testing/mac/buttons.sh /path/to/Nivium.app (as bundle.sh makes it: signed ad hoc). About 45 s.
# The window's buttons take every click, and closing and quitting end the program at once with its tabs kept.
cd "$(dirname "$0")" || exit 1
app=$1; [ -d "$app" ] || { echo "usage: buttons.sh APP"; exit 1; }
work=$(mktemp -d) && [ -n "$work" ] || exit 1
clang -fobjc-arc -O1 -dynamiclib -framework AppKit -o "$work/buttons.dylib" buttons.m && codesign -s - -f "$work/buttons.dylib" 2>/dev/null || exit 1
touch "$work/since"
run() {   # NAME HOW SECONDS [ADDRESS]
  home=$work/$1 log=$work/$1.log p=
  mkdir -p "$home/.config/browser"; printf 'check_updates = false\nrestore_tabs = true\n' > "$home/.config/browser/settings.toml"; : > "$log"
  open -n -g --env HOME="$home" --env DYLD_INSERT_LIBRARIES="$work/buttons.dylib" --env BUTTONS_OUT="$log" --env BUTTONS_HOW="$2" --stderr "$work/$1.err" --stdout "$work/$1.out" "$app" --args $4
  for _ in $(seq $(($3 * 4))); do sleep .25; [ -n "$p" ] || p=$(sed -n 's/^pid //p' "$log"); [ -n "$p" ] && ! kill -0 "$p" 2>/dev/null && break; done
  { grep -E '^(PASS|FAIL|SKIP)' "$log" | sed "s/$/ ($1)/"
    if [ -z "$p" ]; then echo "FAIL did not start ($1)"
    elif kill -0 "$p" 2>/dev/null; then echo "FAIL still running ($1)"; kill -9 "$p"
    elif [ "$2" != clicks ]; then echo "PASS ended ($1)"; [ -z "$4" ] || { find "$home" -name session.json -exec grep -l "$4" {} + | grep -q . && echo "PASS tab kept ($1)" || echo "FAIL tab lost ($1)"; }
    else grep -q '^done' "$log" || echo "FAIL ended early ($1)"; fi
    grep -q panicked "$work/$1.err" && echo "FAIL panicked ($1)"; } > "$work/$1.result"
}
run clicks-page clicks 40 https://example.com/ & run clicks-start clicks 40 & wait
for how in close quit; do run $how-page $how 9 https://example.com/ & run $how-start $how 9 & wait; done
sleep 1; cat "$work"/*.result > "$work/results"
crashes=$(find ~/Library/Logs/DiagnosticReports -maxdepth 1 -name 'Nivium*' -newer "$work/since" | wc -l | tr -d ' ')
[ "$crashes" = 0 ] && echo "PASS no crash report" >> "$work/results" || echo "FAIL $crashes crash reports" >> "$work/results"
cat "$work/results"; echo "$(grep -c '^PASS' "$work/results") ok, $(grep -c '^FAIL' "$work/results") failed"; bad=$(grep -c '^FAIL' "$work/results"); rm -rf "${work:?}"; [ "$bad" = 0 ]
