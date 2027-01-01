#!/bin/bash
# Slim side tabs (side_slim): a strip of the tabs' marks that opens over the page while the pointer is on it. The page must
# not notice any of it: not its size, not the pointer, not the keyboard.
# usage: [WORK=dir] [B=browser] [JOBS=n] side.sh. Exit code: how many failed.
. "$(dirname "$(realpath "${BASH_SOURCE[0]}")")/lib.sh"
# The bar begins at y 48 (the toolbar is above); tabs are 36 px apart; marks at x 27, an open bar's close buttons at x 230.
SIDE_REST=57; SIDE_OPEN=254   # where the page begins: strip 52 + edge 5; bar 249 + edge 5
SIDE_Y=(71 107 143 179 215)   # the tabs
SIDE_COLOURS="Alpha:f4b6b6 Bravo:b6e6b6 Charlie:b6c6f4 Delta:f4e6a0 Echo:d8b6f0"   # as in pages/side.html
SIDE_AWAY="move 1500 900"
S() { python3 "$K/screen.py" "$@"; }
# side_go MORE-SETTINGS "Bravo Charlie" "commands": Alpha and these tabs, the last one in front, then the commands.
side_go() {
  local n s="until 15 Alpha loaded; wait 800"; config side "https_only = false\nside_tabs = true\nside_width = 249.0\n$1"
  for n in $2; do s+="; ctrl 20; wait 500; type ${U#http://}/side.html?n=$n; key 28; until 10 $n loaded; wait 500"; done
  go a side "$s; $SIDE_AWAY; wait 500; $3" "$U/side.html?n=Alpha"
}
# What a picture shows: side_page: the page in front; side_names: the tabs' titles; side_bar: whether the bar is open.
side_page() { local c is; is=$(S colour "$WORK/$1.raw" 1500 1100); for c in $SIDE_COLOURS; do [ "$(S begins "$WORK/$1.raw" 1100 "${c#*:}")" ] && { echo "${c%%:*}"; return; }; done; echo "none ($is)"; }
side_names() { S rows "$WORK/$1.raw" 40 52 180 290 | sed -E 's/\|?New tab$//'; }
side_bar() {   # an open bar's shadow lies on the page: its own colour begins up to 30 px later
  local c x; for c in $SIDE_COLOURS; do x=$(S begins "$WORK/$1.raw" 1100 "${c#*:}"); [ -n "$x" ] && break; done
  if [ -z "$x" ]; then echo "no page"; elif [ $((x - SIDE_REST)) -ge -2 ] && [ $((x - SIDE_REST)) -le 2 ]; then echo shut; elif [ "$x" -ge $((SIDE_OPEN - 2)) ] && [ "$x" -le $((SIDE_OPEN + 30)) ]; then echo open; else echo "page from $x"; fi
}
slim='side_slim = true\n'
MOUSE=' (mousedown|mouseup|click|contextmenu|mousemove) '
side_hover() {   # opens over the page, shuts again; the page keeps its size and the keyboard
  side_go "$slim" "Bravo Charlie" "move 800 300; click; wait 300; type ab; wait 400; $SIDE_AWAY; wait 500; shot @/rest.raw; $(mark hover); move 30 300; wait 600; shot @/open.raw; $SIDE_AWAY; wait 600; shot @/shut.raw; type cd; wait 700; $(mark end)"
  local i marks=; for i in 0 1 2; do [ "$(S drawn "$WORK/rest.raw" 17 $((SIDE_Y[i] - 10)) 20 20)" -gt 10 ] && marks+=1; done
  check "side tabs at rest: marks, no titles, the page beside them" "$marks '$(side_names rest)' $(side_bar rest)" "111 '' shut"
  check "the page's width" "$(sed '/^mark hover$/,$d' "$WORK/log" | grep 'Charlie width' | tail -1 | cut -d' ' -f4)" $((2560 - SIDE_REST))
  local plus="14 $((SIDE_Y[3] - 14)) 27 28" a b; a=$(S size "$WORK/rest.raw" $plus); b=$(S size "$WORK/open.raw" $plus)   # below the three tabs
  check "the + at rest is as big as when open" "$a, $([ "${a% *}" -ge 8 ] && echo big enough)" "$b, big enough"
  check "the pointer on them: they open over the page, with titles" "$(side_bar open) $(side_names open)" "open Alpha|Bravo|Charlie"
  check "the pointer away: shut, the page is all there" "$(side_bar shut) '$(side_names shut)'" "shut ''"
  check "the page's size never changed" "$(between hover end | grep -c ' width ')" 0
  check "typing goes on in the page" "$(between hover end | grep 'typed' | tail -1)" "side Charlie typed abcd"
}
side_click() {   # in the opened bar, beyond the strip: the page beneath must not get it
  side_go "$slim" "Bravo Charlie" "$(mark bar); move 30 ${SIDE_Y[0]}; wait 500; move 150 ${SIDE_Y[0]}; wait 150; click; wait 900; shot @/tab.raw; move 150 1000; wait 200; click; wait 600; shot @/empty.raw; $(mark page); $SIDE_AWAY; wait 800; move 150 1100; wait 600; click; wait 500; $(mark end)"
  check "a click on a tab in the opened bar selects it" "$(side_page tab) $(side_bar tab)" "Alpha open"
  check "a click on its empty part does nothing" "$(side_page empty) $(side_bar empty) $(side_names empty)" "Alpha open Alpha|Bravo|Charlie"
  check "the page beneath gets neither" "$(between bar page | grep -cE "$MOUSE")" 0
  # The same place once the bar is shut: the page does get that one, so the check above would have seen it.
  check "with the bar shut, the same place is the page's" "$(between page end | grep -oE 'Alpha mousedown [0-9]+')" "Alpha mousedown $((150 - SIDE_REST))"
}
side_close() {   # the close buttons; three quick clicks at one place close three tabs
  side_go "$slim" "Bravo Charlie Delta Echo" "move 30 ${SIDE_Y[1]}; wait 500; shot @/five.raw; move 230 ${SIDE_Y[1]}; wait 150; click; wait 900; shot @/four.raw; click; wait 70; click; wait 70; click; wait 1000; shot @/one.raw; $SIDE_AWAY; wait 800; shot @/closed.raw"
  check "a tab's close button in the opened bar" "$(side_names five) > $(side_names four)" "Alpha|Bravo|Charlie|Delta|Echo > Alpha|Charlie|Delta|Echo"
  check "three quick clicks close three tabs" "$(side_names one) $(side_page one)" "Alpha Alpha"
  check "shut after that" "$(side_bar closed)" shut
}
side_menu() {   # a tab's menu reaches beyond the bar
  local menu="150 100 230 330"
  side_go "$slim" "Bravo Charlie" "move 30 ${SIDE_Y[1]}; wait 500; move 150 ${SIDE_Y[1]}; wait 150; rclick; wait 600; shot @/menu.raw; move 330 160; wait 900; shot @/on-menu.raw; key 1; wait 900; shot @/no-menu.raw"
  check "a tab's menu" "$(side_bar menu) $(S find "$WORK/menu.raw" Duplicate $menu | grep -c .)" "open 1"
  check "the bar stays while the pointer is on the menu" "$(side_bar on-menu) $(S find "$WORK/on-menu.raw" Duplicate $menu | grep -c .)" "open 1"
  check "the menu gone and the pointer away: shut" "$(side_bar no-menu) $(S find "$WORK/no-menu.raw" Duplicate $menu | grep -c .)" "shut 0"
}
side_drag() {   # Alpha below Bravo, the pointer wandering off over the page
  side_go "$slim" "Bravo Charlie" "move 30 ${SIDE_Y[0]}; wait 500; move 150 ${SIDE_Y[0]}; wait 150; press; wait 150; move 200 80; move 400 95; move 600 ${SIDE_Y[1]}; wait 800; shot @/drag.raw; release; wait 900; shot @/dropped.raw; move 30 500; wait 600; shot @/order.raw"
  check "dragging a tab: the bar stays open until it is dropped" "$(side_bar drag), $(side_bar dropped)" "open, shut"
  check "the tabs' new order" "$(side_names order)" "Bravo|Alpha|Charlie"
}
side_tap() {   # press and release at once, then away: nothing is dragged along
  side_go "$slim" "Bravo Charlie" "move 30 ${SIDE_Y[0]}; wait 500; move 150 ${SIDE_Y[0]}; wait 150; click; wait 20; move 900 300; wait 900; shot @/tapped.raw; move 900 500; wait 300; move 30 500; wait 600; shot @/order.raw"
  check "a very short click on a tab: selected, and the bar shuts" "$(side_page tapped) $(side_bar tapped)" "Alpha shut"
  check "and the tabs' order is as it was" "$(side_names order)" "Alpha|Bravo|Charlie"
}
side_still() {   # no animations: each picture is taken about 150 ms after the pointer moved
  side_go "${slim}animations = false\n" "Bravo Charlie" "shot @/rest.raw; $(mark hover); move 30 300; shot @/open.raw; $SIDE_AWAY; shot @/shut.raw; wait 300; $(mark end)"
  check "without animations: shut, open with titles, shut" "$(side_bar rest), $(side_bar open) $(side_names open), $(side_bar shut) '$(side_names shut)'" "shut, open Alpha|Bravo|Charlie, shut ''"
  check "without animations: the page's size never changed" "$(between hover end | grep -c ' width ')" 0
}
side_wide() {   # side_slim off: as it always was
  side_go 'side_slim = false\n' "Bravo Charlie" "shot @/rest.raw; $(mark hover); move 30 300; wait 600; shot @/open.raw; $SIDE_AWAY; wait 600; $(mark end)"
  local x; x=$(S begins "$WORK/rest.raw" 1100 b6c6f4)
  check "not slim: titles, and the page beside the whole bar" "$(side_names rest) $([ "${x:-0}" -ge $((SIDE_OPEN - 2)) ] && [ "${x:-0}" -le $((SIDE_OPEN + 2)) ] && echo beside || echo "from ${x:-nowhere}")" "Alpha|Bravo|Charlie beside"
  check "not slim: the page's width" "$(grep 'Charlie width' "$WORK/log" | tail -1 | cut -d' ' -f4)" $((2560 - SIDE_OPEN))
  check "not slim: the pointer changes nothing" "$(S begins "$WORK/open.raw" 1100 b6c6f4) $(between hover end | grep -c ' width ')" "$x 0"
}
hidden='side_slim = true\nside_hidden = true\n'
side_from() { local c x; for c in $SIDE_COLOURS; do x=$(S begins "$WORK/$1.raw" 1100 "${c#*:}"); [ -n "$x" ] && break; done; echo "${x:-none}"; }
side_gone() {   # side_hidden: nothing beside the page until the pointer is at the edge
  side_go "$hidden" "Bravo Charlie" "move 800 300; click; wait 300; shot @/rest.raw; $(mark hover); move 60 300; wait 600; shot @/near.raw; move 7 300; wait 600; shot @/open.raw; move 150 ${SIDE_Y[0]}; wait 200; click; wait 900; shot @/tab.raw; $SIDE_AWAY; wait 600; shot @/shut.raw; $(mark end); move 60 1100; wait 300; click; wait 500"
  check "hidden: the page begins at the edge, no titles" "$(side_from rest) '$(side_names rest)'" "0 ''"
  check "hidden: the page's width" "$(sed '/^mark hover$/,$d' "$WORK/log" | grep 'Charlie width' | tail -1 | cut -d' ' -f4)" 2560
  check "hidden: the pointer near the edge changes nothing" "$(side_from near)" 0
  check "hidden: at the edge they open over the page" "$(side_bar open) $(side_names open)" "open Alpha|Bravo|Charlie"
  check "hidden: a click on a tab selects it, and they stay" "$(side_page tab) $(side_bar tab)" "Alpha open"
  check "hidden: the pointer away: all gone" "$(side_from shut) '$(side_names shut)'" "0 ''"
  check "hidden: the page's size never changed" "$(between hover end | grep 'Charlie width' | grep -c .)" 0
  check "hidden: clicks beside the edge are the page's" "$(sed '1,/^mark end$/d' "$WORK/log" | grep -oE 'Alpha mousedown [0-9]+')" "Alpha mousedown 60"
}
side_gone_still() {   # and without animations
  side_go "${hidden}animations = false\n" "Bravo Charlie" "move 7 300; wait 200; shot @/open.raw; $SIDE_AWAY; wait 200; shot @/shut.raw"
  check "hidden, without animations: open, gone" "$(side_bar open) $(side_names open), $(side_from shut)" "open Alpha|Bravo|Charlie, 0"
}
side_gone_glass() {   # glass: for the eye, nothing of the pane or its shadow at rest
  side_go "${hidden}glass = true\n" "Bravo Charlie" "shot @/rest.raw; move 7 300; wait 600; shot @/open.raw; $SIDE_AWAY; wait 600; shot @/shut.raw"
  check "hidden, glass: open, and gone again" "$(side_names rest) $(side_names open) $(side_names shut)" " Alpha|Bravo|Charlie "
}
side_choose() {   # in the settings, at once
  local list="move 1500 1100; wait 200; tap 1500 300 260 110"
  side_go "$slim" "Bravo" "ctrl 51; wait 1200; tap 0 60 400 700 Appearance; wait 1200; shot @/before.raw; $list Only icons; wait 700; shot @/list.raw; tap 1500 340 260 200 Hidden; wait 1200; shot @/settings.raw; ctrl 17; wait 1000; shot @/after.raw"
  check "chosen in the settings: hidden at once, and kept" "$(side_from after) $(grep -E '^side_(slim|hidden)' "$WORK/cfg-side/browser/settings.toml" | sort | xargs)" "0 side_hidden = true side_slim = true"
}
long="side_close $long"; side_jobs="side_hover side_click side_close side_menu side_drag side_tap side_still side_wide side_gone side_gone_still side_gone_glass side_choose"
side_sheet() {
  sheet 1100 side_hover/rest side_hover/open side_hover/shut side_click/tab side_close/four side_close/one side_menu/on-menu side_menu/no-menu side_drag/drag side_drag/order side_still/open side_wide/rest side_gone/rest side_gone/open side_gone_glass/rest side_gone_glass/open; mv "$WORK/sheet.png" "$WORK/side.png"
  echo "Look at $WORK/side.png: at rest; open; shut; Alpha selected; Bravo closed; three more closed; tab menu; menu gone; dragging; new order; without animations; not slim; hidden: at rest, open; the same with glass."
}
[ "${BASH_SOURCE[0]}" = "$0" ] || return 0
together $side_jobs; side_sheet; echo "$fails failed."; exit "$fails"
