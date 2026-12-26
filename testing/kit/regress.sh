#!/bin/bash
# Everything that worked must still work. usage: [WORK=dir] [B=browser] [JOBS=n] regress.sh [quick]
# quick: without the typing test and the long look at background traffic. Exit code: how many failed.
. "$(dirname "$(realpath "${BASH_SOURCE[0]}")")/lib.sh"; since=$(date '+%F %T')
trackers() { go a plain "until 15 11x =(blocked|LOADED)$; wait 500" $U/trackers.html; check "trackers blocked" "$(count '=blocked')" 9; check "other scripts load" "$(has 'jquery)=LOADED')" yes; }
trackers_servo() { go a servo "until 15 10x =(blocked|LOADED)$; wait 500" $U/trackers.html; check "trackers blocked (Servo)" "$(count '=blocked')" 8; }
# WebSockets, and a server behind another name (www.wikipedia.org is dyna.wikimedia.org): blocked by these rules, and not without.
# $important: a list lets all of wikimedia.org through.
sockets() {
  local seen="until 20 8x =(open|blocked|LOADED)$; wait 500" rules='https_only = false\nown_rules = ["||in.frames.localhost^$websocket", "||dyna.wikimedia.org^$important"]\n'
  config sockets "$rules"; config sockets_off "${rules}trackers_allowed = [\"sub.news.localhost\"]\n"
  go a sockets "wait 4000" $U/ok.js; go a sockets "$seen" $U/sockets.html
  check "sockets to trackers blocked: page, frame, workers" "$(count '^socket from .*=blocked$') $(times 'server got socket')" "5 1"; check "own socket opens" "$(has 'own socket=open')" yes
  check "tracker behind another name blocked, other scripts not" "$(has 'picture by another name=blocked') $(has 'other script=LOADED')" "yes yes"
  go a sockets_off "$seen" $U/sockets.html; check "sockets and names: nothing blocked where trackers are allowed" "$(count '=open$') $(count '=LOADED$') $(count '=blocked$')" "6 2 0"
}
boxes="until 15 5x ^(at load|added later|class changed later|normal text|in a frame)=; wait 500"
boxes_servo() { go a servo "$boxes" $U/hide.html; check "ad boxes hidden (Servo)" "$(count '=hidden')" 4; }
boxes() { go a plain "$boxes" $U/hide.html; check "ad boxes hidden" "$(count '=hidden')" 4; }
third="until 15 7x ^(own|third-party|server got) ; wait 500"
third_servo() { go a servo "$third" $U/third.html; check "foreign cookies and storage blocked (Servo)" "$(has 'after=none') $(has 'third-party storage=blocked') $(has 'got -frame=none') $(has 'own=1')" "yes yes yes yes"; }
third() { go a plain "$third" $U/third.html; check "own cookie" "$(has 'own=1')" yes; check "foreign cookie blocked" "$(has 'after=none')" yes; }
rules() { local r; r=$("$K/rules.sh"); check "own rules, text rules, link cleaning" "$(grep -cE 'text=hidden|other=shown|upward=hidden|attribute=hidden|remove=removed|css=hidden|changed=hidden|back=shown|address=.id=5' <<< "$r")" 9; }
download() { go a plain "served 15 /links.html; wait 1500; move 100 345; click; wait 4000" $U/links.html; check "download" "$(ls "$WORK/downloads")" report.pdf; }
no_https() { go a plain "served 15 /http.html; wait 1500; move 100 245; click; wait 8500; shot @/s1.raw" $U/http.html; }
menu() { go a plain "served 15 /widgets.html; wait 1500; move 1200 240; click; wait 300; type hello; wait 600; rclick; wait 1200; shot @/s2.raw" $U/widgets.html; }
fullscreen() { go a plain "served 15 /full.html; wait 1500; move 100 135; click; wait 2000; key 1; wait 2000" $U/full.html; check "fullscreen and back" "$(awk '{print $3}' "$WORK/log" | sort -n | tail -1) $(awk 'END{print $3 < 1440}' "$WORK/log")" "1440 1"; }
quitting() {
  go q plain "until 15 cookie before=; wait 1500; ctrl 16; gone 8" $U/cookie.html; check "nothing left after quitting" "$(wc -l < "$WORK/left")" 0
  go q plain "until 15 ^cookie before=" $U/cookie.html; check "cookie kept over a restart" "$(has 'before=keep=1')" yes
}
password() {
  go p plain "served 15 /login.html; wait 2500; move 260 160; click; wait 300; type me@test.pl; move 260 210; click; wait 300; type hunter2!; key 28; wait 2500; move 352 219; click; wait 2500; ctrl 38; wait 300; type $U/login.html; key 28; wait 3000; move 260 160; click; wait 1200; move 300 225; click; wait 800; key 28; wait 3000" $U/login.html
  check "password saved and filled" "$(count 'form sent me@test.pl / hunter2!')" 2
  check "password file sealed" "$(grep -c hunter "$WORK/data-p/browser/passwords")" 0
}
unsaved() {
  go a plain "until 15 daily loaded; wait 800; move 310 147; click; wait 400; ctrl 19; wait 1500; key 28; wait 2500; move 100 240; press; wait 200; move 120 270; wait 100; move 140 310; wait 100; move 160 350; wait 300; release; wait 3000" $U/daily.html
  check "unsaved changes: asked, then reloaded" "$(count 'daily loaded')" 2; check "dragging in a page" "$(has 'dropped dragged')" yes
}
look() { config look "theme = \"$1\"\n"; go a look "until 15 ^theme ${1,,}" $U/theme.html; check "pages are ${1,,}" "$(has "theme ${1,,}")" yes; }
dark() { look Dark; }; light() { look Light; }
extension() {
  cp -r "$K/extension" "$WORK/"; sed -i "s/:8123/:$PORT/g" "$WORK/extension/p.js"
  go x plain "served 15 /ext.html; wait 2500; move 2460 64; click; wait 3500; shot @/s3.raw; move 2265 183; click; wait 3500; shot @/s4.raw; wait 1000" $U/ext.html --load-extension="$WORK/extension"
  check "extension in the page" "$(has 'EXT page script=pong')" yes; check "extension popup knows the page" "$(has "EXT popup sees=$U/ext.html")" yes
  check "extension opens a tab" "$(has "welcome opened")" yes; check "pages see no automation" "$(has 'webdriver=false')" yes
  # The popup again and again: after a click into the page, after Esc; its button closes it; after a tab switch.
  local press="move 2460 64; click; wait 2500"
  go x plain "until 15 EXT page script; wait 2500; $press; shot @/e1.raw; move 1200 700; click; wait 1500; $press; shot @/e2.raw; key 1; wait 1500; $press; shot @/e3.raw; $press; shot @/e4.raw; $press; shot @/e5.raw; $press; ctrl 20; wait 1500; ctrl 2; wait 1500; $press; shot @/e6.raw" $U/ext.html --load-extension="$WORK/extension"
  popup() { [ "$(python3 "$K/screen.py" colour "$WORK/$1.raw" 2400 250)" = ffddee ] && echo open || echo shut; }
  check "extension popup each time; its button closes it" "$(for i in 1 2 3 4 5 6; do popup e$i; done | tr '\n' ' ')" "open open open shut open open "
}
traffic() {
  mkdir -p "$WORK/data-g/browser"; cp -r "$WORK/data-a/browser/filters" "$WORK/data-g/browser/"
  go g plain "wait 4500; move 260 160; click; type a@b.pl; wait 3000; ctrl 38; wait 300; type example.com; key 28; wait 115000" $U/login.html --log-net-log="$WORK/net.json"
  local out; out=$(python3 "$K/netlog.py" "$WORK/net.json"); grep -q example.com <<< "$out" || out+=" the visit to example.com is not in the log"
  check "background traffic" "$(grep -v '^[0-9]* GET https\?://example.com/' <<< "$out" | tr '\n' ' ')" ""
}
typing() { local -x SETTLE=4;   # measures time: only when nothing else runs
  local T; T=$({ echo "wait 5000; move 300 392; click; wait 500"; for i in $(seq 44); do echo "time click click 290 382 16 16"; done; echo "move 800 392; click; wait 300"; for i in $(seq 22); do echo "time key 45 600 250 200 280; time key 14 600 250 200 280"; done; } | tr '\n' ';')
  for i in 1 2 3; do go a http "$T" $U/test.html; cp "$WORK/run.txt" "$WORK/kit-lat-$i.txt"; done; python3 "$K/latency.py" "$WORK/kit-lat-"
}
new="$new password quitting extension"; long="$long traffic password rules extension no_https unsaved"
regress_jobs="trackers sockets trackers_servo boxes_servo third_servo rules boxes third download no_https menu fullscreen quitting password unsaved dark light extension"
no_crashes() { check "no crashes" "$(coredumpctl list --since "$since" --no-pager 2>/dev/null | grep -cF -e "$B" -e gecko/engine -e browser-ladybird)" 0; }
regress_sheet() { sheet 1100 no_https/s1 menu/s2 extension/s3 extension/s4; mv "$WORK/sheet.png" "$WORK/regress.png"; echo "Look at $WORK/regress.png: no-https question, context menu, popup, opened tab."; }
[ "${BASH_SOURCE[0]}" = "$0" ] || return 0
rm -rf "$WORK"/data-*
if [ "$1" = quick ]; then together $regress_jobs; else together traffic $regress_jobs; together typing; fi
no_crashes; regress_sheet; echo "$fails failed."; exit "$fails"
