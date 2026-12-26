#!/bin/bash
# Settings: one page with categories in a column; each reachable by a click and by its address, the old addresses, one
# Settings tab at most, the search, a narrow window, and no waiting for animations. Where things are: the table below;
# settings_click checks it against the names on the screen (OCR).
# usage: [WORK=dir] [B=browser] [JOBS=n] settings.sh. Exit code: how many failed.
. "$(dirname "$(realpath "${BASH_SOURCE[0]}")")/lib.sh"
# id:title:y in the column (x 60); in a window under 900 px, icons at x 28, 35 px apart from y 143, and no search.
CATEGORIES="general:General:187 engines:Engines:223 extensions:Extensions:258 privacy:Privacy:294 filters:Filter_lists:330 passwords:Passwords:366 bookmarks:Bookmarks:402 history:History:438 sync:Sync:473 appearance:Appearance:509"
AWAY="ctrl 16; gone 8"   # Settings > Extensions starts Gecko, which counts as crashed when the browser is killed
SEARCH_AT="110 143"; RIGHT="240 70 2320 1370"   # right of the column
OPEN="until 15 cookie; wait 800; ctrl 51; wait 1500"; MENU="move 2536 65; click; wait 700"
S() { python3 "$K/screen.py" "$@"; }
at() { local c; for c in $CATEGORIES; do [ "${c%%:*}" = "$1" ] && echo "move 60 ${c##*:}; click"; done; }
name() { local n=${1#*:}; n=${n%:*}; echo "${n//_/ }"; }
# title SHOT [BOX]: the page's title (wide windows: lists start at x 980, settings at 1030).
title() { S title "$WORK/$1.raw" ${2:-960 118 700 40}; }
# In small letters: in a word on its own, the reader cannot tell S from s.
titles() { local c t; for c in $CATEGORIES; do t=$(title "$1-${c%%:*}"); echo -n "${t,,}|"; done; }
want_titles() { local c t; for c in $CATEGORIES; do t=$(name "$c"); echo -n "${t,,}|"; done; }
settings_click() {
  local c y off= s="$OPEN; shot @/open.raw"; for c in $CATEGORIES; do s+="; $(at "${c%%:*}"); wait 700; shot @/click-${c%%:*}.raw"; done
  go a plain "$s; $AWAY" $U/cookie.html
  for c in $CATEGORIES; do y=$(S find "$WORK/open.raw" "$(name "$c")" 0 70 220 480 | cut -d' ' -f2); [ -n "$y" ] && [ $((y - ${c##*:})) -ge -8 ] && [ $((y - ${c##*:})) -le 8 ] || off+=" $(name "$c")"; done
  [ "$(S find "$WORK/open.raw" "Search settings" 0 70 220 100 | wc -l)" = 1 ] || off+=" search"
  check "the column: all categories and the search field, where the table says" "${off# }" ""
  check "each category by a click" "$(titles click)" "$(want_titles)"
}
settings_address() {
  local c s="until 15 cookie; wait 800"
  for c in $CATEGORIES; do s+="; ctrl 38; wait 300; type browser://settings/${c%%:*}; key 28; wait 1200; shot @/address-${c%%:*}.raw"; done
  for c in passwords filters history bookmarks; do s+="; ctrl 38; wait 300; type browser://$c; key 28; wait 1200; shot @/old-$c.raw"; done
  go a plain "$s; $AWAY" $U/cookie.html; check "each category by its address" "$(titles address)" "$(want_titles)"
  check "the old addresses" "$(for c in passwords filters history bookmarks; do echo -n "$(title old-$c)|"; done)" "Passwords|Filter lists|History|Bookmarks|"
}
settings_one_tab() {   # from the menu, the keys and the address bar, also typed in the tab of a page
  local item="move 2350"
  go a plain "$OPEN; $MENU; $item 654; click; wait 1200; $MENU; $item 549; click; wait 1200; ctrl 35; wait 1200; ctrlshift 24; wait 1200; move 100 24; click; wait 800; ctrl 38; wait 300; type browser://settings/privacy; key 28; wait 1200; ctrl 38; wait 300; type browser://filters; key 28; wait 1500; shot @/tabs.raw" $U/cookie.html
  local tabs; tabs=$(S tabs "$WORK/tabs.raw")
  check "one Settings tab, with the last category" "$(tr '|' '\n' <<< "$tabs" | grep -cxE 'Settings|General|Engines|Extensions|Privacy|Filter lists|Passwords|Bookmarks|History|Sync|Appearance') $(title tabs)" "1 Filter lists"
  echo "      tabs: $tabs"
}
settings_search() {
  local find="$OPEN; move $SEARCH_AT; click; wait 300; type finger; wait 1000" line toggle group
  go a plain "$find; shot @/finger.raw; ctrl 30; type nothingatall; wait 1000; shot @/nothing.raw" $U/cookie.html
  line=$(S find "$WORK/finger.raw" "Protect from fingerprinting" $RIGHT); group=$(S find "$WORK/finger.raw" "Privacy" $RIGHT)
  check "search: the fingerprinting line, under Privacy, and only what matches" "$([ -n "$line" ] && [ -n "$group" ] && [ "${group#* }" -lt "${line#* }" ] && [ -z "$(S find "$WORK/finger.raw" "Block trackers" $RIGHT)" ] && echo yes)" yes
  check "search: nothing found" "$(S find "$WORK/nothing.raw" "Nothing found" $RIGHT | grep -c .)" 1
  toggle=$(S toggle "$WORK/finger.raw" "${line#* }")
  go a plain "$find; move ${toggle:-0 0}; click; wait 1200; ctrl 16; gone 8" $U/cookie.html
  check "a setting changed from a search result" "$(grep -c '^resist_fingerprinting = false' "$WORK/cfg-plain/browser/settings.toml")" 1
}
settings_narrow() {   # 800 x 900: icons only, and they work
  window 800 900
  go a plain "until 15 cookie; wait 500; do @/window-800-900; wait 1500; ctrl 51; wait 1500; shot @/narrow.raw" $U/cookie.html
  # General is open: none of the other names may be anywhere in the window.
  check "narrow: no names in the column" "$(for c in Engines Extensions Privacy Passwords Bookmarks History Appearance; do S find "$WORK/narrow.raw" "$c" 0 70 800 830 | sed "s/.*/$c /"; done)" ""
  check "narrow: icons in the column" "$(for i in 0 1 2 3 4 5 6 7 8 9; do [ "$(S drawn "$WORK/narrow.raw" 14 $((143 + 35 * i - 14)) 28 28)" -gt 30 ] && echo -n 1; done)" 1111111111
  go a plain "until 15 cookie; wait 500; do @/window-800-900; wait 1500; ctrl 51; wait 1500; move 28 248; click; wait 800; shot @/narrow-privacy.raw" $U/cookie.html
  check "narrow: an icon opens its category" "$(title narrow-privacy "70 118 700 40")" Privacy
}
settings_quick() {   # a click right after switching the category counts: nothing waits for the animation (220 ms; the
  # click comes about 170 ms after. The 20 ms: a mouse that leaves a button within a few ms of the click loses the click.)
  local y toggle
  go a plain "$OPEN; $(at privacy); wait 1000; shot @/privacy.raw" $U/cookie.html
  y=$(S find "$WORK/privacy.raw" "HTTPS only" $RIGHT | cut -d' ' -f2); toggle=$(S toggle "$WORK/privacy.raw" "${y:-0}")
  go a plain "$OPEN; $(at general); wait 1000; $(at privacy); wait 20; move ${toggle:-0 0}; click; wait 1200; ctrl 16; gone 8" $U/cookie.html
  check "a click right after switching the category" "$(grep -c '^https_only = false' "$WORK/cfg-plain/browser/settings.toml")" 1
}
long="settings_address settings_quick settings_narrow $long"; settings_jobs="settings_click settings_address settings_one_tab settings_search settings_narrow settings_quick"
settings_sheet() { sheet 1100 settings_click/open settings_one_tab/tabs settings_search/finger settings_search/nothing settings_narrow/narrow settings_narrow/narrow-privacy; mv "$WORK/sheet.png" "$WORK/settings.png"; echo "Look at $WORK/settings.png: Settings; after opening many; search finger; search nothing; narrow; narrow, Privacy."; }
[ "${BASH_SOURCE[0]}" = "$0" ] || return 0
together $settings_jobs; settings_sheet; echo "$fails failed."; exit "$fails"
