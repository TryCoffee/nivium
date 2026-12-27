#!/bin/bash
# Pages with unsaved changes: asked before a tab or the browser closes, and nothing else is slowed or lost.
# usage: [WORK=dir] [B=browser] [JOBS=n] leave.sh ; needs our own CEF for the parts about quitting.
. "$(dirname "$(realpath "${BASH_SOURCE[0]}")")/lib.sh"
there="until 15 loaded; wait 1000"; write="move 300 160; click; type abc; wait 500"; X="move 2534 24; click"; W="ctrl 17"; ENTER="key 28"; ESC="key 1"
tab() { echo "ctrl 20; wait 500; type ${U#http://}/unsaved.html?n=$1; key 28; wait 2500"; }
# In Chromium, or in Gecko (gk_leave_...): then the other engine is Chromium.
engine=Chromium; other=Gecko
leave() { config leave "https_only = false\ndefault_engine = \"$engine\"\n[site_engines]\n\"127.0.0.1\" = \"$other\"\n"; local d=${fresh:-a} do=$1; shift; go "$d" leave "$do$end" "$@"; }
# Killed with the browser, Gecko aborts, which counts as a crash: every run ends by quitting, whatever a page says.
in_gecko() { local engine=Gecko other=Chromium end="; ctrl 16; wait 1200; $ENTER; gone 8" WHO="Gecko: "; "$@"; }
leave_tab() {   # in a new profile
  fresh=l leave "$there; $write; $W; wait 900; shot @/l1.raw; $ESC; wait 600; move 300 160; click; type d; wait 500; $W; wait 900; $ENTER; wait 900; shot @/l2.raw; wait 3000" $U/unsaved.html
  check "asked, stayed, the text is kept" "$(times 'typed abcd')" 1; check "asked again, closed" "$(times 'objects') $(times 'gone')" "2 1"
}
leave_other() {   # its window gets the keyboard while the question is open: Chromium did not tell the page
  leave "$there; $write; ctrl 20; wait 500; type ${U#http://}/unsaved.html?n=b; key 28; until 10 b loaded; wait 1000; mtap 0 0 200 46 unsaved; wait 900; $ESC; wait 600; type d; wait 500" $U/unsaved.html
  check "closed from another tab, stayed: typing goes on" "$(times 'a typed abcd')" 1
}
leave_untouched() { leave "$there; $W; wait 900; shot @/l3.raw; wait 3000" $U/unsaved.html; check "nothing typed: closed at once" "$(times 'objects') $(times 'gone')" "0 1"; }
leave_quit() {
  leave "$there; $write; $(tab b); $X; wait 1500; shot @/l4.raw; $ESC; wait 2500; shot @/l5.raw; $X; wait 1500; $ENTER; gone 7" $U/unsaved.html
  check "quitting: asked, stayed, asked again" "$(times 'unsaved a objects')" 2
  check "the other tab was not touched meanwhile" "$(times 'unsaved b loaded')" 1; check "quit after that" "$(wc -l < "$WORK/left")" 0
}
leave_again() {   # counted before the end, which closes the page
  echo "grep -acF 'unsaved a gone' '$WORK/log' > '$WORK/closed'; true" > "$WORK/count"
  leave "$there; $write; $X; wait 1500; $ESC; wait 500; $X; wait 1500; shot @/l6.raw; $X; wait 3000; shot @/l7.raw; wait 5000; do @/count" $U/unsaved.html
  check "pressing X again does not close it" "$(cat "$WORK/closed") $(times 'unsaved a objects')" "0 2"
}
leave_plain() { leave "$there; $X; gone 7" $U/unsaved.html; check "quits without a question" "$(wc -l < "$WORK/left")" 0; }
leave_stuck() { leave "served 15 /stuck.html; wait 1500; move 300 160; click; type a; wait 900; $W; wait 1800; shot @/l8.raw" $U/stuck.html; check "a stuck page closes" "$(times 'stuck now')" 1; }
leave_last() {   # Gecko sends no fetch from a page being closed (but if it is left for another): beacons only.
  local last=fetch both="1 1"; [ $engine = Chromium ] || { last=beacon; both="1 0"; }
  leave "until 15 loaded; wait 1500; $W; until 6 pagehide $last; wait 1000" $U/gone.html; check "the page's last messages arrive" "$(times 'pagehide beacon') $(times 'pagehide fetch')" "$both"
}
leave_three() {   # Tab a listens but does not object, b and c do: a closes silently, b is given up, the user stays with c.
  leave "$there; move 300 160; click; type saved; wait 500; $(tab b); $write; $(tab c); $write; $X; wait 1500; $ENTER; wait 1500; shot @/l9.raw; $ESC; wait 2500; shot @/l10.raw; wait 5000" "$U/unsaved.html?fine"
  check "quitting: the tab with nothing to say is back" "$(times 'unsaved a loaded')" 2
  # Gecko is asked to quit once more at the end: c, still there, objects again. Whether it can then say that it is gone is
  # chance: the engine cuts scripts off when the last tab of a process closes (Firefox's does, too).
  local kept="1 1 0" now; now="$(times 'unsaved b gone') $(times 'unsaved c objects') $(times 'unsaved c gone')"; [ -z "$end" ] || { kept="1 2"; now=${now% *}; }
  check "the one given up is gone, the other kept" "$now" "$kept"
}
leave_engine() {
  local other="move 900 64; click; wait 300; ctrl 30; type 127.0.0.1:$PORT/unsaved.html?n=gecko; key 28; wait 2000"
  leave "$there; $write; $other; shot @/l11.raw; $ESC; wait 500; shot @/l12.raw; $other; $ENTER; wait 5000; shot @/l13.raw; wait 3000; key 1; ctrl 16; gone 8" $U/unsaved.html
  check "another engine: asked, stayed, asked, loaded" "$(times 'unsaved a objects') $(times 'unsaved gecko loaded')" "2 1"
}
new="$new leave_tab"; long="leave_three leave_engine leave_again leave_quit $long"
leave_jobs="leave_tab leave_other leave_untouched leave_quit leave_again leave_plain leave_stuck leave_last leave_three leave_engine"
gk_leave_jobs=; for j in $leave_jobs; do eval "gk_$j() { in_gecko $j; }"; gk_leave_jobs+=" gk_$j"; done
leave_jobs+=$gk_leave_jobs
leave_sheet() {
  sheet 1100 leave_tab/l1 leave_tab/l2 leave_untouched/l3 leave_quit/l4 leave_quit/l5 leave_again/l6 leave_again/l7 leave_stuck/l8 leave_three/l9 leave_three/l10 leave_engine/l11 leave_engine/l12 leave_engine/l13; mv "$WORK/sheet.png" "$WORK/leave.png"
  echo "Look at $WORK/leave.png: question; new tab; new tab; question over tab a; both tabs; question; question; new tab; question over c; a and c; leave?; address back; Gecko."
}
[ "${BASH_SOURCE[0]}" = "$0" ] || return 0
together $leave_jobs; leave_sheet; echo "$fails failed."; exit "$fails"
