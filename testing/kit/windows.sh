#!/bin/bash
# Several windows: Ctrl+N, Shift+click, a tab moved out; both draw, typing goes to the focused one, closing one leaves the
# other, unsaved pages ask (per window, and on quitting), restoring, a second start, settings shared, fullscreen per window.
# sway tiles the windows side by side: the first takes x 0-1279, the second 1280-2559. Pages: pages/win.html.
# usage: [WORK=dir] [B=browser] [JOBS=n] windows.sh. Exit code: how many failed.
. "$(dirname "$(realpath "${BASH_SOURCE[0]}")")/lib.sh"
W() { echo "$U/win.html?n=$1"; }
NEWWIN="ctrl 49; wait 1500"   # Ctrl+N
X1="move 1254 24; click"; X2="move 2534 24; click"   # each window's own close button, side by side
ENTER="key 28"; ESC="key 1"
# windows NAME: a command that writes down sway's tree; wins NAME: the browser's windows in it ("X Y W H focused fullscreen" each).
windows() { echo "swaymsg -t get_tree > '$WORK/tree-$1.json'" > "$WORK/tree-$1"; echo "do @/tree-$1"; }
wins() { python3 "$K/wins.py" "$WORK/tree-$1.json" "$(cat "$WORK/pid")"; }
count_wins() { wins "$1" | grep -c .; }
win_places() { wins "$1" | cut -d' ' -f1-4 | tr '\n' ';'; }
# going NAME: whether that page still draws: its frame count grew in its last two reports.
going() { grep -a "^win $1 frames " "$WORK/log" | tail -2 | awk 'NR == 1 {a = $4} NR == 2 {print ($4 - a > 10) ? "yes" : "no"}'; }
# win_open NAME: a command that loads that page in the focused window's tab.
win_open() { echo "ctrl 38; wait 300; type ${U#http://}/win.html?n=$1; key 28; until 10 win ${1%%&*} loaded; wait 500"; }
# A second browser started like the first (its own environment: never more than its profile, bus and desktop).
again() {
  cat > "$WORK/again-$1" <<SH
p=\$(cat '$WORK/pid'); env=(); while IFS= read -r -d '' v; do env+=("\$v"); done < /proc/\$p/environ
printf '%s\n' "\${env[@]}" | grep -qxF 'XDG_DATA_HOME=$WORK/data-a' || exit 1
env -i "\${env[@]}" '$B' ${2:-} > '$WORK/again-$1.out' 2>&1 & second=\$!
# It hands over to the running one and ends.
for _ in \$(seq 50); do kill -0 \$second 2>/dev/null || break; sleep .1; done
kill -0 \$second 2>/dev/null && echo stays > '$WORK/again-$1.state' || echo ended > '$WORK/again-$1.state'; sleep 1
SH
  echo "do @/again-$1"
}
win_new() {   # Ctrl+N; both pages draw; typing goes to the focused window only
  go a http "until 15 win A loaded; wait 500; $NEWWIN; $(win_open B); $(windows two); move 1500 260; click; type bb; wait 500; move 200 260; click; type aa; wait 2000; shot @/two.raw" "$(W A)"
  check "Ctrl+N: a second window, beside the first" "$(count_wins two) $(win_places two)" "2 0 0 1280 1440;1280 0 1280 1440;"
  check "both windows' pages draw" "$(going A) $(going B)" "yes yes"
  check "typing goes to the window it is typed into" "$(grep -a 'typed' "$WORK/log" | cut -d' ' -f2,4 | sort | tr '\n' ';')" "A a;A aa;B b;B bb;"
}
win_link() {   # Shift+click on a link
  go a http "served 15 /links.html; wait 1500; stap 0 0 1280 400 plain link; wait 2000; $(windows two); ctrl 16; gone 8" "$U/links.html"
  check "Shift+click on a link, the page just opened: a new window with it" "$(count_wins two) $(grep -c 'widgets.html?plain' "$WORK/log.served") $(grep -c 'links.html' "$WORK/log.served")" "2 1 1"
  # Again: the pages come from the cache now, so what the new window shows is read on the screen.
  go a http "wait 3000; move 1200 900; click; wait 500; stap 0 0 1280 400 plain link; wait 2000; $(windows two); shot @/two.raw" "$U/links.html"
  check "the same after a click into the page" "$(count_wins two) $(tabs two 1280 1100)" "2 widgets"
}
win_move() {   # the second tab, with typed text, moved to a window of its own
  go a http "until 15 win A loaded; wait 500; ctrl 20; wait 500; $(win_open B); move 200 260; click; type abc; wait 500; move 340 24; rclick; wait 600; shot @/menu.raw; tap 0 0 1280 700 Move to new window; wait 2000; $(windows moved); tap 1280 0 1280 700 abc; key 107; type d; wait 800; shot @/moved.raw" "$(W A)"
  check "Move to new window: a window of its own" "$(count_wins moved)" 2
  check "the page moved, not loaded again: the text is kept" "$(times 'win B loaded') $(grep -a 'win B typed' "$WORK/log" | tail -1 | cut -d' ' -f4)" "1 abcd"
  check "the other tab stays in the first window" "$(tabs moved 0 1280) $(going A)" "TabA yes"
}
win_close() {   # one window closed; the other goes on
  go a http "until 15 win A loaded; wait 500; $NEWWIN; $(win_open B); $X2; wait 1500; $(windows one); wait 1500" "$(W A)"
  check "closing one window leaves the other, which goes on" "$(count_wins one) $(going A) $(times 'win B gone')" "1 yes 1"
  check "the browser is still there" "$([ -s "$WORK/left" ] && echo yes)" yes
}
win_unsaved() {   # unsaved text in window 2: closing it asks; Stay keeps it; Close closes only it
  go a http "until 15 win A loaded; wait 500; $NEWWIN; $(win_open 'B&keep'); move 1500 260; click; type x; wait 500; $(mark close); $X2; wait 1200; shot @/asked.raw; $ESC; wait 1000; $(windows stayed); $(mark again); $X2; wait 1200; $ENTER; wait 1500; $(windows closed)" "$(W A)"
  check "closing a window with unsaved text asks; Stay keeps it" "$(count_wins stayed) $(between close again | grep -c 'win B objects') $(between close again | grep -c 'win B gone')" "2 1 0"
  check "asked again, Close: only that window goes" "$(count_wins closed) $(times 'win B objects') $(times 'win B gone') $(times 'win A gone') $(going A)" "1 2 1 0 yes"
}
win_quit() {   # Ctrl+Q with unsaved text in both windows: one question after the other
  go a http "until 15 win A loaded; wait 500; $(win_open 'A&keep'); move 200 260; click; type a; wait 300; $NEWWIN; $(win_open 'B&keep'); move 1500 260; click; type b; wait 500; $(mark quit); ctrl 16; wait 1200; shot @/q1.raw; $ESC; wait 1000; $(windows stayed); $(mark again); ctrl 16; wait 1200; $ENTER; wait 1200; shot @/q2.raw; $ENTER; gone 8" "$(W A)"
  check "Ctrl+Q: asked; Stay keeps both windows and both texts" "$(count_wins stayed) $(between quit again | grep -cE 'objects') $(between quit again | grep -c gone)" "2 1 0"
  check "Ctrl+Q again: one question, then the other, then all is gone" "$(between again end | grep -oE 'win [AB] objects' | sort | tr '\n' ';') $(wc -l < "$WORK/left")" "win A objects;win B objects; 0"
}
win_restore() {   # restore_tabs: both windows come back with their tabs
  config r 'https_only = false\nrestore_tabs = true\n'
  go a r "until 15 win A loaded; wait 500; ctrl 20; wait 500; $(win_open B); $NEWWIN; $(win_open C); wait 500; ctrl 16; gone 8" "$(W A)"
  go a r "until 15 2x win [BC] loaded; wait 2500; $(windows back); shot @/back.raw"
  check "restoring: both windows, with their tabs (in any order)" "$(count_wins back) $(printf '%s\n' "$(tabs back 0 1280)" "$(tabs back 1280 1100)" | sort | tr '\n' ' ')" "2 TabA|TabB TabC "
}
win_closed() {   # restore_tabs: a window closed by its X is kept, does not open by itself, Ctrl+Shift+T brings it back once
  config r 'https_only = false\nrestore_tabs = true\n'
  go a r "until 15 win A loaded; wait 500; ctrl 20; wait 500; $(win_open B); $NEWWIN; $(windows both); $X1; wait 1500; $(windows one); move 2534 24; click; gone 8" "$(W A)"
  check "two windows; the one with pages closed by its X first, then the empty one" "$(count_wins both) $(count_wins one)" "2 1"
  go a r "wait 4000; $(windows start); shot @/start.raw; $(mark key); ctrlshift 20; until 10 win B loaded; wait 1500; $(windows reopened); shot @/reopened.raw; ctrl 16; gone 8"
  check "started again: one empty window, nothing opened by itself" "$(count_wins start) $(sed '/^mark key$/,$d' "$WORK/log" | grep -c loaded)" "1 0"
  check "Ctrl+Shift+T: the closed window, with both pages" "$(count_wins reopened) $(printf '%s\n' "$(tabs reopened 0 1280)" "$(tabs reopened 1280 1100)" | grep -c 'TabA|TabB')" "2 1"
  go a r "until 15 win B loaded; wait 2000; $(windows again); shot @/again.raw; $(mark key); ctrlshift 20; wait 3000; $(windows after)"
  check "after quitting with it open: restored as usual" "$(count_wins again) $(tabs again 0 2560 | grep -c 'TabA|TabB')" "1 1"
  check "and Ctrl+Shift+T does not open it a second time" "$(count_wins after) $(between key end | grep -c 'loaded')" "1 0"
}
# crash: a command that kills the browser at once. kept: the pages in its file of open tabs, "A,B;C" with the closed ones after "/".
crash() { echo "kill -9 \$(cat '$WORK/pid')" > "$WORK/crash"; echo "do @/crash; gone 8"; }
KEPT="data-a/browser/session.json"
kept() {
  python3 -c 'import json, os, sys
if not os.path.exists(sys.argv[1]): print("no file"); sys.exit()
d = json.load(open(sys.argv[1])); part = lambda k: ";".join(",".join(t["url"].split("n=")[-1] for t in w) for w in d[k])
print(part("windows") + "/" + part("closed"))' "$WORK/$KEPT"
}
win_crash() {   # restore_tabs: killed while in use, what was open comes back
  config r 'https_only = false\nrestore_tabs = true\n'
  go a r "until 15 win A loaded; wait 500; ctrl 20; wait 500; $(win_open B); $NEWWIN; $(win_open C); ctrl 20; wait 500; $(win_open D); wait 4000; ctrl 17; wait 4500; $(crash)" "$(W A)"
  check "killed while in use: the open tabs were kept, without the one closed just before" "$(kept)" "A,B;C/"
  go a r "until 15 2x win [BC] loaded; wait 2500; $(windows back); shot @/back.raw; $(crash)"
  check "started again: both windows, with their tabs" "$(count_wins back) $(printf '%s\n' "$(tabs back 0 1280)" "$(tabs back 1280 1100)" | sort | tr '\n' ' ')$(times loaded)" "2 TabA|TabB TabC 2"
  # As if it had crashed soon after the start twice in a row.
  sed -i -E 's/"running":[0-9]+/"running":2/' "$WORK/$KEPT"
  go a r "wait 4000; $(windows start); $(mark key); ctrlshift 20; until 10 win C loaded; ctrlshift 20; until 10 win B loaded; wait 1500; $(windows reopened)"
  check "crashed soon after the start again and again: nothing opens by itself" "$(count_wins start) $(sed '/^mark key$/,$d' "$WORK/log" | grep -c loaded)" "1 0"
  check "Ctrl+Shift+T brings the windows back, one after the other" "$(count_wins reopened) $(between key end | grep -c loaded)" "3 2"
}
win_crash_off() {   # without restore_tabs, and with clear_on_exit
  go a http "until 15 win A loaded; wait 500; ctrl 20; wait 500; $(win_open B); wait 4500; $(crash)" "$(W A)"
  go a http "wait 4000; $(windows start); $(mark key); ctrlshift 20; until 10 win B loaded; wait 1500; $(windows reopened); ctrl 16; gone 8"
  check "tabs not to come back: none do after a crash" "$(count_wins start) $(sed '/^mark key$/,$d' "$WORK/log" | grep -c loaded)" "1 0"
  check "but Ctrl+Shift+T brings them" "$(count_wins reopened) $(between key end | grep -c loaded)" "2 1"
  check "quit as usual: nothing is kept" "$(kept)" "no file"
  config c 'https_only = false\nrestore_tabs = true\nclear_on_exit = true\n'; echo '{"windows":[[{"url":"'"$(W Z)"'","engine":"Chromium","pinned":false}]],"closed":[],"running":0}' > "$WORK/$KEPT"
  echo "[ -e '$WORK/$KEPT' ] && echo there > '$WORK/looked' || echo none > '$WORK/looked'" > "$WORK/look"
  go a c "until 15 win A loaded; wait 4500; do @/look; ctrl 16; gone 8" "$(W A)"
  check "with clear data on exit: nothing is kept while it runs either, and nothing comes back" "$(cat "$WORK/looked") $(times loaded) $(kept)" "none 1 no file"
}
# below PID TEXT: how many processes below that one have TEXT in their command line.
below() { python3 -I - "$1" "$2" <<'PY'
import os, sys
up = {}
for p in filter(str.isdigit, os.listdir('/proc')):
    try: s = open(f'/proc/{p}/stat').read(); up[int(p)] = int(s[s.rindex(')') + 2:].split()[1])
    except OSError: pass
found = {int(sys.argv[1])}
while more := {p for p, q in up.items() if q in found} - found: found |= more
def said(p):
    try: return open(f'/proc/{p}/cmdline', errors='replace').read()
    except OSError: return ''
print(sum(sys.argv[2] in said(p) for p in found))
PY
}
gk_alone() {   # Gecko for new pages: Chromium does not run until a page needs it (ui/src/chromium/life.rs)
  config alone "https_only = false\ndefault_engine = \"Gecko\"\n[site_engines]\n\"127.0.0.1\" = \"Chromium\"\n"; rm -f "$WORK/chromiums"
  { declare -f below; echo "below \$(cat '$WORK/pid') --type= >> '$WORK/chromiums'"; } > "$WORK/count"
  go a alone "until 20 win A loaded; wait 3000; do @/count; $(again gecko "$(W B)"); until 10 win B loaded; do @/count; $(again chromium "http://127.0.0.1:${U##*:}/win.html?n=C"); until 15 win C loaded; do @/count; wait 2500; shot @/woken.raw; ctrl 16; gone 8" "$(W A)"
  check "Gecko only: no Chromium runs; another program's address opens at once" "$(sed -n 1,2p "$WORK/chromiums" | paste -sd' ') $(cat "$WORK/again-gecko.state" "$WORK/again-chromium.state" | paste -sd' ')" "0 0 ended ended"
  check "a site that wants Chromium: it starts then, and the page draws" "$([ "$(sed -n 3p "$WORK/chromiums")" -ge 4 ] && echo runs) $(going C)" "runs yes"
}
gk_lists() {   # a new profile with Gecko: the browser gets the filter lists by itself
  config alone "https_only = false\ndefault_engine = \"Gecko\"\n"; rm -rf "$WORK/data-a"
  { sed -n "/<<'SH'\$/,/^SH\$/p" "$K/lib.sh" | sed '1d;$d' | sed -n '1,2p'; } > "$WORK/lists"
  echo "for _ in \$(seq 150); do bash '$WORK/lists' && exit; sleep .2; done" > "$WORK/listed"
  { declare -f below; echo "below \$(cat '$WORK/pid') --type= > '$WORK/chromiums'"; } > "$WORK/count"
  go a alone "until 20 win A loaded; do @/listed; do @/count; ctrl 16; gone 8" "$(W A)"
  check "Gecko only: the filter lists arrive without Chromium" "$(bash "$WORK/lists" && echo all) $(cat "$WORK/chromiums")" "all 0"
}
win_again() {   # the browser started again while it runs
  go a http "until 15 win A loaded; wait 500; $(again plain); $(windows plain); move 200 260; click; wait 500; $(again address "$(W Z)"); until 10 win Z loaded; wait 1000; $(windows address); shot @/again.raw" "$(W A)"
  check "started again without an address: a new window" "$(count_wins plain)" 2
  check "with an address: a tab in the window used last" "$(count_wins address) $(tabs again 0 1280)" "2 TabA|TabZ"
  check "the second start hands over and ends, both times" "$(cat "$WORK/again-plain.state" "$WORK/again-address.state" 2>/dev/null | tr '\n' ' ')" "ended ended "
}
win_setting() {   # the theme changed in window 2 reaches window 1's page
  go a http "until 15 theme light; wait 500; $NEWWIN; ctrl 51; wait 1500; tap 1280 100 400 200 Search settings; type theme; wait 1000; tap 1280 100 1280 600 Follow the system; wait 600; tap 1280 100 1280 800 Dark; until 10 theme dark; wait 500" "$U/theme.html"
  check "a setting changed in one window shows in the other" "$([ "$(times 'theme dark')" -ge 1 ] && echo yes)" yes
}
win_last() {   # both windows closed: nothing is left
  go a http "until 15 win A loaded; wait 500; $NEWWIN; $(win_open B); $X2; wait 1500; move 2534 24; click; gone 8" "$(W A)"
  check "after closing the last window nothing is left" "$(wc -l < "$WORK/left")" 0
}
win_full() {   # F11 in window 2
  go a http "until 15 win A loaded; wait 500; $NEWWIN; $(win_open B); wait 1000; $(mark full); key 87; wait 1500; $(windows full); shot @/full.raw; $(mark back); key 87; wait 1500; $(windows back)" "$(W A)"
  check "fullscreen: the focused window only" "$(wins full | awk '{print $5, $6}' | sort | tr '\n' ';')" "0 0;1 1;"
  check "its page fills the screen, and the other page keeps its size" "$(between full back | grep 'win B height' | tail -1 | cut -d' ' -f4) $(between full back | grep -c 'win A height')" "1440 0"
  check "and back" "$(wins back | cut -d' ' -f1,6 | tr '\n' ';')" "0 0;1280 0;"
}
S() { python3 "$K/screen.py" "$@"; }
# tabs SHOT X W: the tabs' titles there, without spaces (OCR glues "Tab A")
tabs() { S tabs "$WORK/$1.raw" $2 $3 | tr -d ' '; }
new="gk_lists $new"; long="win_crash win_crash_off win_quit win_restore win_unsaved $long"; windows_jobs="win_new win_link win_move win_close win_unsaved win_quit win_restore win_closed win_crash win_crash_off win_again gk_alone gk_lists win_setting win_last win_full"
windows_sheet() { sheet 1100 win_new/two win_move/menu win_move/moved win_unsaved/asked win_quit/q1 win_quit/q2 win_restore/back win_again/again win_full/full; mv "$WORK/sheet.png" "$WORK/windows.png"; echo "Look at $WORK/windows.png: two windows; tab menu; moved; asked; quitting asked; second question; restored; started again; fullscreen."; }
[ "${BASH_SOURCE[0]}" = "$0" ] || return 0
together $windows_jobs; windows_sheet; echo "$fails failed."; exit "$fails"
