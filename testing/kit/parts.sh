#!/bin/bash
# Hiding parts of a page for good, in Chromium and Gecko: by pointing at them, and with the page's menu; what the page's own style
# insists on, an ad in a frame and the box around it, what must be scrolled to first, pop-ups that keep the page from scrolling,
# dialogs. Then the way back, and that a page cannot make more of it. Page: pages/parts.html, which reports what of it is seen.
# usage: [WORK=dir] [B=browser] [JOBS=n] parts.sh. Exit code: how many failed.
. "$(dirname "$(realpath "${BASH_SOURCE[0]}")")/lib.sh"
bye="ctrl 16; gone 8"
pshield='move 2476 64; click; wait 600'
choose="$pshield; tap 2100 90 460 500 Hide something; wait 500"
tap_bar() { echo "tap 700 90 1200 80 $1; wait 500"; }
to() { echo "move $1 $2; wait 250"; }   # a place on the page, as the screen counts
# on_page A B: what is on the page between two marks, at last. drawn Q: what was there when the page was first drawn.
on_page() { between "$1" "$2" | grep -a '^parts' | tail -1 | cut -d: -f2-; }
drawn() { grep -a "^first $1:" "$WORK/log" | tail -1 | cut -d: -f2-; }
parts_point() {   # ENGINE
  config parts "https_only = false\ndefault_engine = \"$1\"\n"; WHO="$1: "
  go a parts "until 15 ^parts 1; wait 700; $choose; shot @/begun.raw; $(to 240 285); shot @/aim.raw; $(mark a); click; wait 500; shot @/hidden.raw; $(mark b); $(to 770 220); shot @/aim-ad.raw; click; wait 500; $(mark c); $(tap_bar 'Hide more'); shot @/more.raw; $(mark d); $(tap_bar Undo); $(mark e); $(to 1300 175); click; wait 500; $(mark f); $(to 1300 400); scroll 20; wait 600; shot @/scrolled.raw; click; wait 500; $(mark g); $(to 300 800); scroll 20; wait 600; scroll -20; wait 600; $(mark h); key 1; wait 400; shot @/over.raw; $(to 240 175); click; wait 400; $(mark i); ctrl 38; type ${U#http://}/parts.html?2; key 28; until 10 ^parts 2; wait 600; shot @/again.raw; $pshield; shot @/menu.raw; tap 2100 90 460 500 Show again; until 10 2x ^first 2; wait 600; shot @/back.raw; $(mark j); $bye" "$U/parts.html?1"
  check "a click hides just that" "$(on_page a b)" " card11 card20 card31 slot1 ad1 stubborn1 deep1 veil0 ask0 dialog0"
  check "an ad in its frame" "$(on_page b c)" " card11 card20 card31 slot1 ad0 stubborn1 deep1 veil0 ask0 dialog0"
  check "and the box around it" "$(on_page c d)" " card11 card20 card31 slot0 ad0 stubborn1 deep1 veil0 ask0 dialog0"
  check "one step back" "$(on_page d e)" " card11 card20 card31 slot1 ad0 stubborn1 deep1 veil0 ask0 dialog0"
  check "what insists on being shown" "$(on_page e f)" " card11 card20 card31 slot1 ad0 stubborn0 deep1 veil0 ask0 dialog0"
  check "what must be scrolled to in its box" "$(between f g | grep -ac '^inner scrolled')$(on_page f g)" "1 card11 card20 card31 slot1 ad0 stubborn0 deep0 veil0 ask0 dialog0"
  check "the page scrolls meanwhile" "$(between g h | grep -a '^scrolled' | uniq | tr '\n' ' ')" "scrolled true scrolled false "
  check "the page hears no click before it is over, then it does" "$(between a h | grep -acE '^heard (click|mousedown) [^d]')/$(between h i | grep -a '^heard click')" "0/heard click card1"
  # Chromium's pages begin while their rules are on the way: 12 to 22 ms on this tiny page, which draws itself at once.
  local when=first; [ "$1" = Chromium ] && when=parts
  check "hidden the next time" "$(awk '/^first 2/{n++} n==1' "$WORK/log" | grep -a "^$when 2" | tail -1 | cut -d: -f2-)" " card11 card20 card31 slot1 ad0 stubborn0 deep0 veil0 ask0 dialog0"
  check "shown again" "$(drawn 2)" " card11 card21 card31 slot1 ad1 stubborn1 deep1 veil0 ask0 dialog0"
  check "the page finds no trace" "$(grep -a '^trace' "$WORK/log" | sort -u)" "trace none"
}
parts_menu() {   # ENGINE: from the page's own menu, on a page made larger (from its first moment, though it waits for the rules); it is kept over a restart, until trackers are allowed there
  config partsm "https_only = false\ndefault_engine = \"$1\"\n[site_zoom]\n\"sub.news.localhost\" = 1.25\n"; WHO="$1: "
  go a partsm "until 15 ^parts 1; wait 700; $(to 240 470); rclick; wait 700; shot @/pagemenu.raw; tap 200 300 700 800 Hide this part; wait 700; shot @/bymenu.raw; $bye" "$U/parts.html?1"
  check "hidden from the page's menu" "$(tail -1 "$WORK/log" | cut -d: -f2-)" " card11 card21 card30 slot1 ad1 stubborn1 deep1 veil0 ask0 dialog0"
  go a partsm "until 15 ^parts 3; wait 500; shot @/restarted.raw; $bye" "$U/parts.html?3"; check "after a restart, too" "$(drawn 3)" " card11 card21 card30 slot1 ad1 stubborn1 deep1 veil0 ask0 dialog0"
  sed -i '1i trackers_allowed = ["sub.news.localhost"]' "$WORK/cfg-partsm/browser/settings.toml"; sed -i '2,${/^trackers_allowed/d}' "$WORK/cfg-partsm/browser/settings.toml"
  go a partsm "until 15 ^parts 4; wait 500; $pshield; shot @/allowed.raw; $bye" "$U/parts.html?4"; check "not where trackers are allowed, nor can one there" "$(drawn 4)|$(python3 "$K/screen.py" text "$WORK/allowed.raw" 2100 90 460 500 | grep -c 'Hide something')" " card11 card21 card31 slot1 ad1 stubborn1 deep1 veil0 ask0 dialog0|0"
}
parts_cover() {   # ENGINE: what covers the page and keeps it from scrolling; a dialog, which keeps everything else from working
  config partsc "https_only = false\ndefault_engine = \"$1\"\n"; WHO="$1: "
  go a partsc "until 15 ^parts veil; wait 700; $(to 300 800); scroll 20; wait 500; $(mark a); $choose; $(to 1000 880); shot @/veil.raw; click; wait 500; shot @/noask.raw; $(to 300 1000); click; wait 500; key 1; wait 300; $(to 300 800); scroll 20; wait 600; shot @/free.raw; $(mark b); $bye" "$U/parts.html?veil"
  check "what covers the page goes, and the page scrolls again" "$(grep -a -B99 '^mark a' "$WORK/log" | grep -ac '^scrolled')/$(on_page a b)/$(between a b | grep -a '^scrolled' | head -1)" "0/ card11 card21 card31 slot1 ad1 stubborn1 deep1 veil0 ask0 dialog0/scrolled true"
  go a partsc "until 15 ^parts veil; wait 500; $(to 300 800); scroll 20; wait 600; shot @/free2.raw; $bye" "$U/parts.html?veil"; check "the next time, too" "$(drawn veil)/$(has 'scrolled true')" " card11 card21 card31 slot1 ad1 stubborn1 deep1 veil0 ask0 dialog0/yes"
  go a partsc "until 15 ^parts dialog: .* dialog1; wait 500; $choose; $(to 1280 770); shot @/dialog.raw; click; wait 500; $(mark a); shot @/nodialog.raw; key 1; wait 300; $(to 240 175); click; wait 400; $(mark b); $bye" "$U/parts.html?dialog"
  check "a dialog goes, and the page works again" "$(tail -3 "$WORK/log" | grep -ac 'dialog0$')/$(between a b | grep -a '^heard click')" "0/heard click card1"
  go a partsc "until 15 ^parts dialog; wait 1500; shot @/nodialog2.raw; $(to 240 175); click; wait 400; $bye" "$U/parts.html?dialog"; check "the next time, too" "$(has 'dialog1')/$(grep -a '^heard click' "$WORK/log")" "no/heard click card1"
}
gk_parts_narrow() {   # a narrow window beside its tabs: all that the bar offers fits
  config partsn "https_only = false\ndefault_engine = \"Gecko\"\nside_tabs = true\n"; echo 'swaymsg "[app_id=.*]" floating enable, resize set 700 900, move position 100 100' > "$WORK/small"
  go a partsn "until 15 ^parts; wait 700; do @/small; wait 1200; move 553 123; click; wait 600; tap 300 130 500 400 Hide something; wait 600; $(to 500 350); click; wait 600; shot @/narrow.raw; $bye" "$U/parts.html?1"
  check "in a narrow window" "$(for w in Undo 'more around it' Done; do python3 "$K/screen.py" find "$WORK/narrow.raw" "$w" 345 140 455 120 > /dev/null && echo "$w"; done | paste -sd,)" "Undo,more around it,Done"
}
for e in point menu cover; do eval "cr_parts_$e() { parts_$e Chromium; }; gk_parts_$e() { parts_$e Gecko; }"; done
long="cr_parts_point gk_parts_point $long"; parts_jobs="cr_parts_point gk_parts_point cr_parts_menu gk_parts_menu cr_parts_cover gk_parts_cover gk_parts_narrow"
if [ "${BASH_SOURCE[0]}" = "$0" ]; then together ${ONLY:-$parts_jobs}; echo "$fails failed."; exit "$fails"; fi
