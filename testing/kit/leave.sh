#!/bin/bash
# Pages with unsaved changes: asked before a tab or the browser closes, and nothing else is slowed or lost.
# usage: [WORK=dir] [B=browser] leave.sh ; needs our own CEF for the parts about quitting.
. "$(dirname "$(realpath "$0")")/lib.sh"; serve; trap unserve EXIT; fails=0
config leave 'https_only = false\n[site_engines]\n"127.0.0.1" = "Servo"\n'; has() { grep -acF "$1" "$WORK/log"; }
check() { if [ "$2" = "$3" ]; then echo "ok    $1"; else echo "FAIL  $1: '$2', not '$3'"; fails=$((fails+1)); fi; }
write="move 300 160; click; type abc; wait 500"; X="move 2534 24; click"; W="ctrl 17"; ENTER="key 28"; ESC="key 1"
open2="ctrl 20; wait 500; type ${U#http://}/unsaved.html?n=b; key 28; wait 2500"
go l leave "wait 4500; $write; $W; wait 900; shot @/l1.raw; $ESC; wait 600; move 300 160; click; type d; wait 500; $W; wait 900; $ENTER; wait 900; shot @/l2.raw" $U/unsaved.html
check "asked, stayed, the text is kept" "$(has 'typed abcd')" 1; check "asked again, closed" "$(has 'objects') $(has 'gone')" "2 1"
go l leave "wait 4500; $W; wait 900; shot @/l3.raw" $U/unsaved.html; check "nothing typed: closed at once" "$(has 'objects') $(has 'gone')" "0 1"
go l leave "wait 4500; $write; $open2; $X; wait 1500; shot @/l4.raw; $ESC; wait 2500; shot @/l5.raw; $X; wait 1500; $ENTER; wait 2500" $U/unsaved.html
check "quitting: asked, stayed, asked again" "$(has 'unsaved a objects')" 2
check "the other tab was not touched meanwhile" "$(has 'unsaved b loaded')" 1; check "quit after that" "$(left l | wc -l)" 0
go l leave "wait 4500; $write; $X; wait 1500; $ESC; wait 500; $X; wait 1500; shot @/l6.raw; $X; wait 3000; shot @/l7.raw" $U/unsaved.html
check "pressing X again does not close it" "$(has 'unsaved a gone')" 0
go l leave "wait 4500; $X; wait 2500" $U/unsaved.html; check "quits without a question" "$(left l | wc -l)" 0
go l leave "wait 4500; move 300 160; click; type a; wait 900; $W; wait 1800; shot @/l8.raw" $U/stuck.html; check "a stuck page closes" "$(has 'stuck now')" 1
go l leave "wait 3000; $W; wait 1500" $U/gone.html; check "the page's last messages arrive" "$(has 'pagehide beacon') $(has 'pagehide fetch')" "1 1"
# Tab a listens but does not object, b and c do: a closes silently, b is given up, the user stays with c.
tab() { echo "ctrl 20; wait 500; type ${U#http://}/unsaved.html?n=$1; key 28; wait 2000; $write"; }
go l leave "wait 4500; move 300 160; click; type saved; wait 500; $(tab b); $(tab c); $X; wait 1500; $ENTER; wait 1500; shot @/l9.raw; $ESC; wait 2500; shot @/l10.raw" "$U/unsaved.html?fine"
check "quitting: the tab with nothing to say is back" "$(has 'unsaved a loaded')" 2; check "the one given up is gone, the other kept" "$(has 'unsaved b gone') $(has 'unsaved c gone')" "1 0"
other="move 900 64; click; wait 300; ctrl 30; type 127.0.0.1:8123/unsaved.html?n=servo; key 28; wait 2000"
go l leave "wait 4500; $write; $other; shot @/l11.raw; $ESC; wait 500; shot @/l12.raw; $other; $ENTER; wait 5000; shot @/l13.raw" $U/unsaved.html
check "another engine: asked, stayed, asked, loaded" "$(has 'unsaved a objects') $(has 'unsaved servo loaded')" "2 1"
sheet 1100 l1 l2 l3 l4 l5 l6 l7 l8 l9 l10 l11 l12 l13; echo "$fails failed. $WORK/sheet.png: question; new tab; new tab; question over tab a; both tabs; question; question; new tab; question over c; a and c; leave?; address back; Servo."; exit $((fails > 0))
