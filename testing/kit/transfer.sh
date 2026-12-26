#!/bin/bash
# Between pages and other programs: the clipboard (text, HTML, pictures, in and out), the middle-click selection, dragging
# files in and links, pictures and words out, a link between two of our windows, and a big clipboard picture that must
# not hold up typing. Other programs: wl-copy/wl-paste and wayclient.py (a window that drags or takes drops), all in the
# test desktop. Page: pages/transfer.html (the page area begins at y 92).
# usage: [WORK=dir] [B=browser] [JOBS=n] [ENGINE=Gecko] transfer.sh. Exit code: how many failed.
. "$(dirname "$(realpath "${BASH_SOURCE[0]}")")/lib.sh"
EDIT="move 200 420; click; wait 300"; TEXT="move 200 970; click; wait 300"; DROPZONE="300 232"; FILEINPUT="120 545"
PICTURE="120 688"; LINK="108 824"
PASTE="ctrl 47"; COPY="ctrl 46"; DOWN="key 108"
CFG=http; COPYPIC="$DOWN; $DOWN; $DOWN"
case "$ENGINE" in Gecko) CFG=gecko COPYPIC="$DOWN; $DOWN";; Ladybird) CFG=lady;; Servo) CFG=servo;; esac
SELECT="move 150 884; click; click; click; wait 400"   # the words: a triple click selects their paragraph
OTHER="1900 700"   # wayclient's window: sway puts it on the right
T() { echo "$U/transfer.html"; }
# run NAME 'shell': a command (`do`) that runs this in the test desktop; its output in WORK/NAME.out
run() { printf '%s\n' "$2" > "$WORK/$1"; echo "do @/$1"; }
got() { cat "$WORK/$1.out" 2>/dev/null; }
logline() { grep -a "^transfer $1" "$WORK/log" | head -1; }
tr_paste_in() {   # text, HTML and a PNG from another program, pasted into the page
  python3 -c "from PIL import Image; Image.new('RGB',(40,30),(200,30,30)).save('$WORK/red.png')"
  go a "$CFG" "until 15 transfer loaded; wait 500; $(run c1 "wl-copy 'plain from outside'"); $EDIT; $PASTE; wait 800; $(run c2 "wl-copy --type text/html '<b>bold from outside</b>'"); $PASTE; wait 800; $(run c3 "wl-copy --type image/png < '$WORK/red.png'"); $PASTE; wait 1000" "$(T)"
  check "text pasted in" "$(grep -a '^transfer paste' "$WORK/log" | sed -n 1p | grep -o 'text="plain from outside"')" 'text="plain from outside"'
  check "HTML pasted in" "$(grep -a '^transfer paste' "$WORK/log" | sed -n 2p | grep -o 'html="<b>bold from outside</b>"')" 'html="<b>bold from outside</b>"'
  check "a PNG pasted in, as a file" "$(grep -a '^transfer paste' "$WORK/log" | sed -n 3p | grep -oE 'Files.* files=[^ ]+:[0-9]+' | grep -oE ':[0-9]+$')" ":$(stat -c %s "$WORK/red.png")"
}
tr_copy_out() {   # the page's words as text and HTML, a picture by its menu (Copy image: $COPYPIC)
  go a "$CFG" "until 15 transfer loaded; wait 500; $SELECT; $COPY; wait 600; $(run p1 "wl-paste -n > '$WORK/p1.out'; wl-paste -n -t text/html > '$WORK/p1h.out'"); move $PICTURE; rclick; wait 700; $COPYPIC; key 28; wait 1000; $(run p2 "wl-paste -l > '$WORK/p2.out'; wl-paste -t image/png | head -c 8 | od -An -tx1 | tr -d ' ' > '$WORK/p2h.out'")" "$(T)"
  check "words copied out as text" "$(got p1)" "Some words to select"
  check "and as HTML" "$(grep -c 'Some words to select' "$WORK/p1h.out")" 1
  check "Copy image: a PNG on the clipboard" "$(grep -cx image/png "$WORK/p2.out") $(cat "$WORK/p2h.out")" "1 89504e470d0a1a0a"
}
tr_middle() {   # the selection: from another program into the page, and from the page out
  go a "$CFG" "until 15 transfer loaded; wait 500; $(run m1 "wl-copy --primary 'middle from outside'"); $TEXT; wait 300; mclick; wait 1000; $SELECT; wait 500; $(run m2 "wl-paste --primary -n > '$WORK/m2.out'")" "$(T)"
  check "middle click pastes the other program's selection" "$(grep -a '^transfer typed' "$WORK/log" | tail -1)" "transfer typed middle from outside"
  check "the page's selection reaches other programs" "$(got m2)" "Some words to select"
}
# drag NAME FILE TYPE...: a command that starts wayclient's dragging window, with this file's bytes as these types
drag() { local n=$1 f=$2; shift 2; run "drag-$n" "setsid python3 '$K/wayclient.py' drag '$f' $* > '$WORK/$n.out' 2>&1 < /dev/null & sleep 1.5"; }
from_other() { echo "move $OTHER; press; wait 200; move 1500 600; wait 200; move $1; wait 300; move $(( ${1% *} + 5 )) ${1#* }; wait 300; release; wait 1200"; }
tr_files_in() {   # a file dragged in from a file manager: onto the drop zone, onto a file input
  printf 'hello there\n' > "$WORK/hello.txt"; printf 'file://%s\r\n' "$WORK/hello.txt" > "$WORK/uri"
  go a "$CFG" "until 15 transfer loaded; wait 500; $(drag zone "$WORK/uri" text/uri-list); $(from_other "$DROPZONE"); $(from_other "$FILEINPUT")" "$(T)"
  check "a file dragged onto the page: it gets the file" "$(logline drop | grep -oE 'files=hello.txt:12')" "files=hello.txt:12"
  check "and onto a file input" "$(logline file)" "transfer file hello.txt:12"
  check "the other program was told it went" "$(grep -c '^finished' "$WORK/zone.out")" 2
}
# taker: a command that starts wayclient's window that takes drops; its log WORK/taken
taker() { run taker "rm -f '$WORK/taken'; setsid python3 '$K/wayclient.py' drop '$WORK/taken' > '$WORK/taker.out' 2>&1 < /dev/null & sleep 1.5"; }
to_other() { local to=${2:-$OTHER}; echo "move $1; press; wait 200; move $(( ${1% *} + 30 )) ${1#* }; wait 100; move $(( ${1% *} + 34 )) ${1#* }; wait 200; move 1500 700; wait 200; move $to; wait 300; move $(( ${to% *} + 5 )) ${to#* }; wait 300; release; wait 1500"; }
tr_out() {   # a link, the picture and words dragged out to another program
  go a "$CFG" "until 15 transfer loaded; wait 500; $(taker); $(to_other "$LINK"); $(run k1 "cp '$WORK/taken' '$WORK/k1.out'; : > '$WORK/taken'"); $(to_other "$PICTURE"); $(run k2 "cp '$WORK/taken' '$WORK/k2.out'; : > '$WORK/taken'"); $SELECT; $(to_other "150 884"); $(run k3 "cp '$WORK/taken' '$WORK/k3.out'")" "$(T)"
  check "a link dragged out: its address" "$(grep -oE "data text/uri-list [0-9]+ bytes: '[^']*widgets.html\?dragged" "$WORK/k1.out" | grep -c .)" 1
  check "the picture dragged out: as a picture or its address" "$(grep -cE 'data (image/png|text/uri-list) [1-9]' "$WORK/k2.out" | awk '{print ($1 > 0) ? "yes" : "no"}')" yes
  check "words dragged out: the text, and HTML" "$(grep -oE "data text/plain;charset=utf-8 [0-9]+ bytes: 'Some words to select'" "$WORK/k3.out" | grep -c .) $(grep -c 'data text/html' "$WORK/k3.out")" "1 1"
}
tr_between() {   # a link from one of our windows to the other
  go a "$CFG" "until 15 transfer loaded; wait 500; ctrl 49; wait 1500; ctrl 38; wait 300; type ${U#http://}/transfer.html; key 28; until 10 2x transfer loaded; wait 800; $(to_other "$LINK" "$((1280 + ${DROPZONE% *})) ${DROPZONE#* }")" "$(T)"
  check "a link dragged from one window to the other" "$(logline drop | grep -oE 'uri="[^"]*widgets.html\?dragged' | grep -c .)" 1
}
tr_big() {   # a 20 MB picture on the clipboard: typing in the page does not wait for it
  python3 -c "
import os; from PIL import Image; Image.frombytes('RGB',(2600,2600),os.urandom(2600*2600*3)).save('$WORK/big.png', compress_level=0)"
  go a "$CFG" "until 15 transfer loaded; wait 500; $(run b1 "wl-copy --type image/png < '$WORK/big.png'"); $(mark typing); $TEXT; type abcdef; until 3 transfer typed abcdef; $(mark typed)" "$(T)"
  check "a $(( $(stat -c %s "$WORK/big.png") / 1000000 )) MB picture on the clipboard: typing goes on at once" "$(between typing typed | grep -c 'typed abcdef')" 1
}
long="tr_out tr_files_in $long"; transfer_jobs="tr_paste_in tr_copy_out tr_middle tr_files_in tr_out tr_between tr_big"
transfer_sheet() { :; }
[ "${BASH_SOURCE[0]}" = "$0" ] || return 0
together $transfer_jobs; echo "$fails failed."; exit "$fails"
