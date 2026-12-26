#!/bin/bash
# Modifier keys that must not stay down for pages (a window closed with the desktop's own shortcut while its key is still
# down; the right Ctrl and Shift held over a click), and the browser's own right-click menus: a tab's, and a text field's.
# Page: pages/mods.html, which reports every key and click with the modifiers it is told of.
# usage: [WORK=dir] [B=browser] [JOBS=n] menus.sh. Exit code: how many failed.
. "$(dirname "$(realpath "${BASH_SOURCE[0]}")")/lib.sh"
M() { echo "$U/mods.html"; }
PROBE="key 14; wait 200; move 500 900; click; wait 300"   # Backspace and a click in the page of the first window
# told A B: with which modifiers the page heard Backspace and the click between two marks.
told() { between "$1" "$2" | grep -aE '^keydown Backspace|^click HTML' | sed -E 's/.* with ([^ ]*).*/\1/' | tr '\n' ' '; }
stuck() {   # NAME-OF-THE-SETTINGS ENGINE
  echo "swaymsg kill > /dev/null" > "$WORK/kill"
  local new="ctrl 49; wait 1500; ctrl 38; wait 300; type ${U#http://}/mods.html; key 28; until 20 2x mods loaded; wait 800; move 1580 160; click; wait 300"
  go a "$1" "until 20 mods loaded; wait 800; move 300 160; click; type a; wait 300; $PROBE; $new; $(mark super); down 125; mods 64; wait 100; do @/kill; wait 600; up 125; mods 0; wait 300; $PROBE; $(mark ctrl); ctrl 38; wait 300; down 97; mods 4; wait 100; move 500 900; click; wait 200; up 97; mods 0; wait 200; $PROBE; $(mark shift); ctrl 38; wait 300; down 54; mods 1; wait 100; move 500 900; click; wait 200; up 54; mods 0; wait 200; $PROBE; $(mark end); ctrl 16; gone 8" "$(M)"
  check "a window closed while the Super key is down: no page thinks it still is ($2)" "$(told super ctrl)" "none none "
  check "the right Ctrl held over a click counts for that click only ($2)" "$(told ctrl shift)" "ctrl none none "
  check "the same with the right Shift ($2)" "$(told shift end)" "shift none none "
}
stuck_chromium() { stuck http Chromium; }; stuck_gecko() { stuck gecko Gecko; }; stuck_lady() { local WORK="${XDG_RUNTIME_DIR:-/tmp}/nm-$BASHPID"; mkdir -p "$WORK"; configs; serve; stuck lady Ladybird; unserve; rm -rf "${WORK:?}"; }   # a short path, as in engines.sh `cookies_stay`
super_click() {   # the Super key says nothing about a link: Gecko took it for the Mac's Cmd
  go a gecko "served 15 /links.html; wait 1500; down 125; mods 64; wait 100; tap 0 90 1280 400 plain link; wait 300; up 125; mods 0; wait 1500; shot @/one.raw; ctrl 16; gone 8" "$U/links.html"
  check "a click with the Super key down: no new tab (Gecko)" "$(grep -c 'widgets.html?plain' "$WORK/log.served") $(python3 "$K/screen.py" text "$WORK/one.raw" 0 0 600 46 | grep -oE 'links|widgets' | tr '\n' ' ')" "1 widgets "
}
reads() { python3 "$K/screen.py" many "$WORK/$1.raw" "$2" 0 0 2560 700; }
tab_menu() {
  local open="move 120 24; rclick; wait 500"
  go a http "until 15 mods loaded; wait 800; $open; shot @/open.raw; move 1500 1000; click; wait 400; shot @/page.raw; $open; move 1500 66; click; wait 400; shot @/bar.raw; $open; move 1500 1000; rclick; wait 400; shot @/right.raw; key 1; $open; key 1; wait 400; shot @/escape.raw" "$(M)"
  check "a tab's menu opens" "$(reads open Duplicate)" 1
  check "it closes: by a click on the page, on the toolbar, a right click, Escape" "$(for s in page bar right escape; do reads $s Duplicate; done | tr '\n' ' ')" "0 0 0 0 "
}
field_menu() {
  local open="move 900 66; rclick; wait 500" pick="tap 850 80 300 300" page="move 300 160; click; wait 200"
  go a http "until 15 mods loaded; wait 800; $open; shot @/open.raw; $pick Copy; wait 300; $(mark copied); $page; ctrl 47; wait 400; $open; $pick Cut; wait 400; shot @/cut.raw; $open; $pick Paste; wait 300; $open; $pick Select all; wait 300; type zebra; wait 400; shot @/typed.raw; $page; key 14; wait 300; $(mark cut); ctrl 30; type ${U#http://}/mods.html?go; ctrl 30; ctrl 46; wait 300; $open; $pick Paste and go; until 10 2x mods loaded; wait 500; shot @/went.raw; $(mark closing); $open; move 1500 1000; click; wait 400; shot @/page.raw; $(mark closed); click; wait 300; $(mark next); $open; move 1500 1000; rclick; wait 400; shot @/right.raw; key 1; $open; key 1; wait 400; shot @/escape.raw" "$(M)"
  check "the address field's menu opens" "$(reads open 'Paste and go')" 1
  check "Copy there, pasted into the page: the whole address" "$(between copied cut | grep -a '^keydown Backspace' | cut -d' ' -f6)" "$(M)"
  check "Cut leaves nothing in the field; Paste and Select all, then typing: only that is in it" "$(reads cut 'enter an address') $(python3 "$K/screen.py" text "$WORK/typed.raw" 138 50 300 30 | grep -oi zebra)" "1 zebra"
  check "Paste and go" "$(grep -c 'mods.html?go' "$WORK/log.served") $(times 'mods loaded')" "1 2"
  check "the click that closes it is not the page's, the next one is" "$(between closing closed | grep -c '^click') $(between closed next | grep -c '^click')" "0 1"
  check "it closes: by a click on the page, a right click, Escape" "$(for s in page right escape; do reads $s 'Paste and go'; done | tr '\n' ' ')" "0 0 0 "
}
field_menus() {   # the other fields: find bar, a bookmark's name (a box over the page), the settings' search
  go a http "until 15 mods loaded; wait 800; ctrl 33; wait 400; type link; wait 300; move 2200 116; rclick; wait 500; shot @/find.raw; tap 2150 130 300 200 Select all; wait 300; type zebra; wait 300; shot @/found.raw; key 1; wait 200; key 1; wait 300; ctrl 32; wait 700; move 2360 146; rclick; wait 500; shot @/name.raw; tap 2300 150 260 200 Cut; wait 300; type new; key 28; wait 500; ctrl 51; wait 900; move 80 140; rclick; wait 500; shot @/search.raw; ctrl 16; gone 8" "$(M)"
  check "the find bar's menu; Select all there" "$(reads find 'Select all') $(python3 "$K/screen.py" text "$WORK/found.raw" 2157 114 100 24 | grep -oi zebra)" "1 zebra"
  check "the bookmark box' menu: Cut its name, another typed" "$(reads name 'Select all') $(python3 "$K/bookmarks.py" "$WORK/data-a/browser/places.json" | cut -f1)" "1 new"
  check "the settings' search field has one" "$(reads search 'Select all')" 1
}
new="$new stuck_lady"; long="stuck_gecko stuck_lady field_menu $long"; menus_jobs="stuck_chromium stuck_gecko stuck_lady super_click tab_menu field_menu field_menus"
menus_sheet() { sheet 1100 tab_menu/open field_menu/open field_menus/find field_menus/name; mv "$WORK/sheet.png" "$WORK/menus.png"; echo "Look at $WORK/menus.png: a tab's menu; the address field's; the find bar's; the bookmark box'."; }
[ "${BASH_SOURCE[0]}" = "$0" ] || return 0
together ${ONLY:-$menus_jobs}; [ -n "$ONLY" ] || menus_sheet; echo "$fails failed."; exit "$fails"
