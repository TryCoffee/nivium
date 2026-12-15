#!/bin/bash
# A profile made by one browser must work in a newer one. usage: [WORK=dir] upgrade.sh OLD NEW
. "$(dirname "$(realpath "$0")")/lib.sh"; old=$1; new=$2; fails=0
check() { if [ "$2" = "$3" ]; then echo "ok    $1"; else echo "FAIL  $1: got '$2', want '$3'"; fails=$((fails+1)); fi; }
rm -rf "$WORK/data-up"; serve; trap unserve EXIT
B=$old; go up plain "wait 6000; ctrl 16; wait 5000" $U/cookie.html
go up plain "wait 5000; move 260 160; click; wait 300; type me@test.pl; move 260 210; click; wait 300; type hunter2!; key 28; wait 2500; move 352 219; click; wait 1500; ctrl 16; wait 5000" $U/login.html
B=$new; go up plain "wait 6000; ctrl 16; wait 5000" $U/cookie.html; check "cookie kept" "$(grep -cF 'before=keep=1' "$WORK/log")" 1
go up plain "wait 5000; move 260 160; click; wait 1200; move 300 225; click; wait 800; key 28; wait 1500" $U/login.html
check "password filled" "$(grep -c 'form sent me@test.pl / hunter2!' "$WORK/log")" 1
exit $((fails > 0))
