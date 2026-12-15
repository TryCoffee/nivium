#!/bin/bash
# Everything that worked must still work. usage: [WORK=dir] [B=browser] regress.sh [quick]
# quick: without the typing test and the 100 s look at background traffic.
. "$(dirname "$(realpath "$0")")/lib.sh"
fails=0
check() { if [ "$2" = "$3" ]; then echo "ok    $1"; else echo "FAIL  $1: got '$2', want '$3'"; fails=$((fails+1)); fi; }
count() { grep -c "$1" "$WORK/log"; }
has() { grep -qF "$1" "$WORK/log" && echo yes || echo no; }
since=$(date '+%F %T'); rm -rf "$WORK"/data-*; serve
trap unserve EXIT
go a plain "wait 14000" $U/trackers.html   # the first start downloads the blocklists
go a plain "wait 4500" $U/trackers.html; check "trackers blocked" "$(count '=blocked')" 9; check "other scripts load" "$(has 'jquery)=LOADED')" yes
go a servo "wait 6000" $U/trackers.html; check "trackers blocked (Servo)" "$(count '=blocked')" 8
go a servo "wait 6000" $U/hide.html; check "ad boxes hidden (Servo)" "$(count '=hidden')" 4
go a servo "wait 6000" $U/third.html; check "foreign cookies and storage blocked (Servo)" "$(has 'after=none') $(has 'third-party storage=blocked') $(has 'got -frame=none') $(has 'own=1')" "yes yes yes yes"
r=$("$K/rules.sh"); check "own rules, text rules, link cleaning" "$(grep -cE 'text=hidden|other=shown|upward=hidden|attribute=hidden|remove=removed|css=hidden|changed=hidden|back=shown|address=.id=5' <<< "$r")" 9; serve
go a plain "wait 4500" $U/hide.html; check "ad boxes hidden" "$(count '=hidden')" 4
go a plain "wait 4500" $U/third.html; check "own cookie" "$(has 'own=1')" yes; check "foreign cookie blocked" "$(has 'after=none')" yes
rm -f "$WORK"/downloads/*; go a plain "wait 4500; move 100 345; click; wait 2000" $U/links.html; check "download" "$(ls "$WORK/downloads")" report.pdf
go a plain "wait 4500; move 100 245; click; wait 8500; shot @/s1.raw" $U/http.html
go a plain "wait 5000; move 1200 240; click; wait 300; type hello; wait 600; rclick; wait 1200; shot @/s2.raw" $U/widgets.html
go a plain "wait 5000; move 100 135; click; wait 2000; key 1; wait 2000" $U/full.html; check "fullscreen and back" "$(awk '{print $3}' "$WORK/log" | sort -n | tail -1) $(awk 'END{print $3 < 1440}' "$WORK/log")" "1440 1"
go q plain "wait 5000; ctrl 16; wait 8000" $U/cookie.html; check "nothing left after quitting" "$(left q | wc -l)" 0
go q plain "wait 4000" $U/cookie.html; check "cookie kept over a restart" "$(has 'before=keep=1')" yes
go p plain "wait 5000; move 260 160; click; wait 300; type me@test.pl; move 260 210; click; wait 300; type hunter2!; key 28; wait 2500; move 352 219; click; wait 2500; ctrl 38; wait 300; type $U/login.html; key 28; wait 3000; move 260 160; click; wait 1200; move 300 225; click; wait 800; key 28; wait 1500" $U/login.html
check "password saved and filled" "$(count 'form sent me@test.pl / hunter2!')" 2
check "password file sealed" "$(grep -c hunter "$WORK/data-p/browser/passwords")" 0
go a plain "wait 5000; move 310 147; click; wait 400; ctrl 19; wait 1500; key 28; wait 2500; move 100 240; press; wait 200; move 120 270; wait 100; move 140 310; wait 100; move 160 350; wait 300; release; wait 700" $U/daily.html
check "unsaved changes: asked, then reloaded" "$(count 'daily loaded')" 2; check "dragging in a page" "$(has 'dropped dragged')" yes
for c in Dark Light; do config look "theme = \"$c\"\n"; go a look "wait 4500" $U/theme.html; check "pages are ${c,,}" "$(has "theme ${c,,}")" yes; done
go x plain "wait 6000; move 2460 64; click; wait 3500; shot @/s3.raw; move 2265 183; click; wait 3500; shot @/s4.raw" $U/ext.html --load-extension="$K/extension"
check "extension in the page" "$(has 'EXT page script=pong')" yes; check "extension popup knows the page" "$(has "EXT popup sees=$U/ext.html")" yes
check "extension opens a tab" "$(has "welcome opened")" yes; check "pages see no automation" "$(has 'webdriver=false')" yes
if [ "$1" != quick ]; then
  rm -rf "$WORK/data-g"; mkdir -p "$WORK/data-g/browser"; cp -r "$WORK/data-a/browser/filters" "$WORK/data-g/browser/"
  go g plain "wait 4500; move 260 160; click; type a@b.pl; wait 3000; ctrl 38; wait 300; type example.com; key 28; wait 100000" $U/login.html --log-net-log="$WORK/net.json"
  check "background traffic" "$(python3 "$K/netlog.py" "$WORK/net.json" | grep -v example.com | tr '\n' ' ')" ""
  rm -f "$RAW"/kit-lat-*; T=$({ echo "wait 5000; move 300 392; click; wait 500"; for i in $(seq 44); do echo "time click click 290 382 16 16"; done; echo "move 800 392; click; wait 300"; for i in $(seq 22); do echo "time key 45 600 250 200 280; time key 14 600 250 200 280"; done; } | tr '\n' ';')
  for i in 1 2 3; do RUN=kit-lat-$i go a http "$T" $U/test.html; done; python3 "$K/latency.py" kit-lat-
fi
crashes=$(coredumpctl list --since "$since" --no-pager 2>/dev/null | grep -cF "$B"); check "no crashes" "$crashes" 0
sheet 1100 s1 s2 s3 s4
echo "$fails failed. Look at $WORK/sheet.png: no-https question, context menu, popup, opened tab."; exit $((fails > 0))
