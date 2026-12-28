#!/bin/bash
# Glass, both kinds (glass_*: True glass, frost_*: Frosted glass): the window's background and its panes, the page with round
# corners in it. Nothing of a page may show where it is not, and the page must not notice.
# usage: [WORK=dir] [B=browser] [JOBS=n] glass.sh. Exit code: how many failed.
. "$(dirname "$(realpath "${BASH_SOURCE[0]}")")/lib.sh"
G() { python3 "$K/screen.py" "$@"; }
G_ON='https_only = false\nglass = true\ntheme = "Dark"\n'; FROST='glass_kind = "Frosted"\n'
# The window is all of the desktop, 2560x1440; the page 8 px from its left, right and lower edge.
G_CORNERS="9,1430 2550,1430"; G_EDGES="30,1430 1200,1430 2530,1430 9,1400 2550,1400 1200,700"
Alpha=f4b6b6; Bravo=b6e6b6
g_at() { local p f=$1; shift; for p in "$@"; do G colour "$WORK/$f.raw" "${p%,*}" "${p#*,}"; done | sort -u | tr '\n' ' ' | sed 's/ $//'; }
# How light and how colourful a place is: "dark red", "light blue", "dark grey" ...
g_tone() { python3 -c '
import sys; r,g,b=(int(sys.argv[1][i:i+2],16) for i in (0,2,4)); m=(r+g+b)/3
print("dark" if m<110 else "light", "grey" if max(r,g,b)-min(r,g,b)<8 else ("red" if r==max(r,g,b) else "green" if g==max(r,g,b) else "blue"))' "$1"; }
g_tab() { echo "ctrl 20; wait 500; type ${U#http://}/side.html?n=$1; key 28; until 10 $1 loaded; wait 700"; }
frost_page() { G_ON+=$FROST; glass_page; }; frost_full() { G_ON+=$FROST; glass_full; }; frost_menus() { G_ON+=$FROST; glass_menus; }
frost_own() { G_ON+=$FROST; glass_own; }; frost_side() { G_ON+=$FROST; glass_side; }
glass_page() {   # its corners are round, its edges straight; other pages leave no trace on our own
  config g "$G_ON"; local set="ctrl 51; wait 1500"
  go a g "until 15 Alpha loaded; wait 900; shot @/page.raw; $(mark a); $set; shot @/over-red.raw; ctrl 17; wait 800; $(g_tab Bravo); $set; shot @/over-green.raw; $(mark b)" "$U/side.html?n=Alpha"
  check "the page's edges" "$(g_at page $G_EDGES)" $Alpha
  check "its corners are not the page" "$(g_at page $G_CORNERS | grep -c $Alpha)" 0
  check "around it: dark" "$(for p in 3,1000 1200,1436 1700,20; do g_tone "$(g_at page $p)" | cut -d' ' -f1; done | sort -u)" dark
  check "our own pages show nothing of the page" "$(for p in 700,1300 1300,1300 2400,300 1300,100; do [ "$(g_at over-red $p)" = "$(g_at over-green $p)" ] && echo same; done | sort | uniq -c | xargs)" "4 same"
}
glass_full() {   # fullscreen: the page to the last pixel, and back
  config g "$G_ON"
  go a g "until 15 Alpha loaded; wait 900; key 87; wait 1500; shot @/full.raw; key 87; wait 1500; shot @/back.raw; $(mark b)" "$U/side.html?n=Alpha"
  check "fullscreen: all of it is the page" "$(g_at full 0,0 2559,0 0,1439 2559,1439 1200,700)" $Alpha
  check "and back" "$(g_at back $G_EDGES) $(g_at back $G_CORNERS | grep -c $Alpha)" "$Alpha 0"
}
glass_menus() {   # menus and boxes over the page are solid: words on them can be read
  config g "$G_ON"
  go a g "until 15 Alpha loaded; wait 900; ctrl 33; wait 900; shot @/find.raw; key 1; wait 400; move 100 24; rclick; wait 900; shot @/menu.raw; key 1; wait 600; shot @/none.raw" "$U/side.html?n=Alpha"
  check "the box for finding: dark, its corner the page's" "$(g_tone "$(g_at find 2380,120)" | cut -d' ' -f1) $(g_at find 2380,1300)" "dark $Alpha"
  check "a tab's menu" "$(G find "$WORK/menu.raw" Duplicate 60 20 300 400 | grep -c .) $(g_tone "$(g_at menu 310,200)" | cut -d' ' -f1)" "1 dark"
  check "gone" "$(g_at none 310,200)" $Alpha
}
glass_switch() {   # in the settings, at once: off, True glass, Frosted glass, off
  config g 'https_only = false\ntheme = "Light"\nstart_picture = "None"\n'; local open="ctrl 51; wait 1200; tap 0 60 400 700 Appearance; wait 1200"
  # The list in the line "Glass", and what it offers below it.
  local list="move 1500 1100; wait 200; tap 1500 390 260 70" offer="wait 700; tap 1500 440 260 160"
  go a g "until 15 Alpha loaded; wait 900; shot @/off.raw; $open; shot @/before.raw; $list Off; $offer True glass; wait 1200; shot @/settings.raw; ctrl 17; wait 1000; shot @/on.raw; $open; $list True glass; wait 700; shot @/list.raw; $offer Frosted glass; wait 1200; shot @/settings2.raw; ctrl 17; wait 1000; shot @/frosted.raw; $open; $list Frosted glass; $offer Off; wait 900; ctrl 17; wait 1000; shot @/again.raw" "$U/side.html?n=Alpha"
  check "off: the page to the window's edge" "$(g_at off 1,1000 0,1439 1200,1439)" $Alpha
  check "True glass: round corners, a light background" "$(g_at on $G_EDGES) $(g_at on $G_CORNERS | grep -c $Alpha) $(g_tone "$(g_at on 3,1000)" | cut -d' ' -f1)" "$Alpha 0 light"
  check "Frosted glass, too" "$(g_at frosted $G_EDGES) $(g_at frosted $G_CORNERS | grep -c $Alpha) $(g_tone "$(g_at frosted 3,1000)" | cut -d' ' -f1)" "$Alpha 0 light"
  check "kept" "$(grep -E '^glass' "$WORK/cfg-g/browser/settings.toml" | sort | xargs)" "glass = false glass_kind = Frosted"
  check "and off again" "$(g_at again 1,1000 0,1439 1200,1439)" $Alpha
}
# One of our own pages is on screen when the window gets smaller: nothing of the page before may stick out of it. Then the
# page again, in the window's new size.
g_smaller() {
  config g "${G_ON//glass = true/glass = $2}default_engine = \"$1\"\n"; window 1500 900
  echo "swaymsg \"[pid=\$(cat '$WORK/pid')] floating disable\" > /dev/null" > "$WORK/large"
  go a g "until 15 Alpha loaded; wait 1200; ctrl 51; wait 1200; do @/window-1500-900; wait 1200; shot @/small.raw; ctrl 17; wait 1200; shot @/page.raw; ctrl 20; wait 900; do @/large; wait 1200; shot @/large.raw; ctrl 17; wait 1200; shot @/full.raw; ctrl 16; wait 2500" "$U/side.html?n=Alpha"
  local desktop=000000
  check "$1, glass $2: nothing beside the smaller window" "$(g_at small 1600,300 2400,1300 300,1000 1400,1300 2559,1439)" $desktop
  check "the page again, in the window" "$(g_at page 700,870 1400,700) $(g_at page 1600,300 300,1000)" "$Alpha $desktop"
  check "and large" "$(g_at full 2400,1300 1200,700)" $Alpha
}
glass_smaller() { g_smaller Gecko true; }; glass_smaller_cr() { g_smaller Chromium true; }; plain_smaller() { g_smaller Gecko false; }; plain_smaller_cr() { g_smaller Chromium false; }
glass_rest() {   # what moves comes to rest: the same picture 1.5 s after a change of tabs, and nothing is drawn any more
  config g "$G_ON"
  go a g "until 15 Alpha loaded; wait 900; $(g_tab Bravo); ctrl 15; wait 60; shot @/moving.raw; wait 1500; shot @/still.raw; wait 700; shot @/still2.raw" "$U/side.html?n=Alpha"
  # Without the clock's corner: the tabs and the toolbar.
  check "still" "$(python3 -c '
import sys; a,b,c=(open(sys.argv[1]+"/"+n+".raw","rb").read()[:2560*3*78] for n in ("moving","still","still2")); print("moved" if a!=b else "never moved", "rests" if b==c else "still moving")' "$WORK")" "moved rests"
}
glass_own() {   # the background follows the start page's picture
  python3 -c 'import sys; from PIL import Image; Image.new("RGB",(1600,900),(200,30,20)).save(sys.argv[1])' "$WORK/red.jpg"
  config g "${G_ON}start_picture = \"Own\"\nstart_own = \"$WORK/red.jpg\"\n"
  go a g "until 15 Alpha loaded; wait 1500; shot @/own.raw; ctrl 20; wait 1500; shot @/start.raw" "$U/side.html?n=Alpha"
  check "a red picture: a dark red background" "$(g_tone "$(g_at own 3,1000)"), $(g_tone "$(g_at own 1200,1436)")" "dark red, dark red"
  check "the picture itself on the start page" "$(g_at start 1200,1300 | cut -c1-1)" c
}
glass_side() {   # with side tabs, wide and slim
  config g "${G_ON}side_tabs = true\nside_width = 249.0\n"; config s "${G_ON}side_tabs = true\nside_slim = true\nside_width = 249.0\n"
  go a g "until 15 Alpha loaded; wait 900; $(g_tab Bravo); move 1500 900; wait 400; shot @/wide.raw" "$U/side.html?n=Alpha"
  check "wide: the page's width" "$(grep 'Bravo width' "$WORK/log" | tail -1 | cut -d' ' -f4) from $(G begins "$WORK/wide.raw" 1100 $Bravo)" "2295 from 257"
  check "the tabs" "$(for y in 56 90 128; do G text "$WORK/wide.raw" 40 $y 180 32; done | xargs)" "Alpha Bravo New tab"
  go a s "until 15 Alpha loaded; wait 900; $(g_tab Bravo); move 1500 900; wait 600; shot @/shut.raw; $(mark a); move 30 300; wait 700; shot @/open.raw; move 1500 900; wait 700; shot @/shut2.raw; $(mark b)" "$U/side.html?n=Alpha"
  check "slim: where the page begins, shut, open, shut" "$(G begins "$WORK/shut.raw" 1100 $Bravo) $([ "$(G begins "$WORK/open.raw" 1100 $Bravo)" -gt 240 ] && echo open) $(G begins "$WORK/shut2.raw" 1100 $Bravo)" "60 open 60"
  check "the page's size never changed" "$(between a b | grep -c ' width ')" 0
}
glass_jobs="glass_page glass_full glass_menus glass_switch glass_own glass_side glass_rest glass_smaller glass_smaller_cr plain_smaller plain_smaller_cr frost_page frost_full frost_menus frost_own frost_side"
glass_sheet() { sheet 1100 glass_page/page glass_page/over-red glass_menus/find glass_menus/menu glass_switch/on glass_switch/settings glass_switch/frosted glass_switch/settings2 glass_own/own glass_own/start glass_side/wide glass_side/open; mv "$WORK/sheet.png" "$WORK/glass.png"; echo "Look at $WORK/glass.png"; }
[ "${BASH_SOURCE[0]}" = "$0" ] || return 0
together $glass_jobs; glass_sheet; echo "$fails failed."; exit "$fails"
