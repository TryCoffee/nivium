#!/bin/bash
# Everything that worked must still work. usage: [WORK=dir] [B=browser] [JOBS=n] regress.sh [quick]
# quick: without the typing test and the long look at background traffic. Exit code: how many failed.
. "$(dirname "$(realpath "${BASH_SOURCE[0]}")")/lib.sh"; since=$(date '+%F %T')
trackers() { go a plain "until 15 11x =(blocked|LOADED)$; wait 500" $U/trackers.html; check "trackers blocked" "$(count '=blocked')" 9; check "other scripts load" "$(has 'jquery)=LOADED')" yes; }
# WebSockets, and a server behind another name (www.wikipedia.org is dyna.wikimedia.org): blocked by these rules, and not without.
# $important: a list lets all of wikimedia.org through.
sockets() {
  local seen="until 20 8x =(open|blocked|LOADED)$; wait 500" rules='https_only = false\nown_rules = ["||in.frames.localhost^$websocket", "||dyna.wikimedia.org^$important"]\n'
  config sockets "$rules"; config sockets_off "${rules}trackers_allowed = [\"sub.news.localhost\"]\n"
  go a sockets "wait 4000" $U/ok.js; go a sockets "$seen" $U/sockets.html
  check "sockets to trackers blocked: page, frame, workers" "$(count '^socket from .*=blocked$') $(times 'server got socket')" "5 1"; check "own socket opens" "$(has 'own socket=open')" yes
  check "tracker behind another name blocked, other scripts not" "$(has 'picture by another name=blocked') $(has 'other script=LOADED')" "yes yes"
  config sockets_named "${rules/%]\\n/, \"@@||www.wikipedia.org^\$cname\"]\\n}"; go a sockets_named "wait 4000" $U/ok.js; go a sockets_named "$seen" $U/sockets.html; check "a list may say that another name does not matter" "$(has 'picture by another name=LOADED') $(count '^socket from .*=blocked$')" "yes 5"
  go a sockets_off "$seen" $U/sockets.html; check "sockets and names: nothing blocked where trackers are allowed" "$(count '=open$') $(count '=LOADED$') $(count '=blocked$')" "6 2 0"
}
boxes="until 15 5x ^(at load|added later|class changed later|normal text|in a frame)=; wait 500"
boxes() { go a plain "$boxes" $U/hide.html; check "ad boxes hidden" "$(count '=hidden')" 4; }
third="until 15 7x ^(own|third-party|server got) ; wait 500"
third() { go a plain "$third" $U/third.html; check "own cookie" "$(has 'own=1')" yes; check "foreign cookie blocked" "$(has 'after=none')" yes; }
rules() { local r; r=$("$K/rules.sh"); check "own rules, text rules, link cleaning" "$(grep -cE 'text=hidden|other=shown|upward=hidden|attribute=hidden|remove=removed|css=hidden|changed=hidden|back=shown|address=.id=5' <<< "$r")" 9; }
download() { go a plain "served 15 /links.html; wait 1500; move 100 345; click; wait 4000" $U/links.html; check "download" "$(ls "$WORK/downloads")" report.pdf; }
no_https() { go a plain "served 15 /http.html; wait 1500; move 100 245; click; wait 8500; shot @/s1.raw" $U/http.html; check "a site without https is asked about" "$(python3 "$K/screen.py" text "$WORK/s1.raw" 900 690 760 40 | grep -o 'no encrypted connection')" "no encrypted connection"; }
menu() { go a plain "served 15 /widgets.html; wait 1500; move 1200 240; click; wait 300; type hello; wait 600; rclick; wait 1200; shot @/s2.raw" $U/widgets.html; }
fullscreen() { go a plain "served 15 /full.html; wait 1500; move 100 135; click; wait 2000; key 1; wait 2000" $U/full.html; check "fullscreen and back" "$(awk '{print $3}' "$WORK/log" | sort -n | tail -1) $(awk 'END{print $3 < 1440}' "$WORK/log")" "1440 1"; }
quitting() {
  go q plain "until 15 cookie before=; wait 1500; ctrl 16; gone 8" $U/cookie.html; check "nothing left after quitting" "$(wc -l < "$WORK/left")" 0
  go q plain "until 15 ^cookie before=" $U/cookie.html; check "cookie kept over a restart" "$(has 'before=keep=1')" yes
}
password() { password_in plain p; }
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
# Chromium pins each extension to a toolbar of its own, which nobody sees, and laid that out anew for every frame: half a
# processor core for nothing. At rest the engine's main thread does next to nothing, extensions or not.
at_rest() {
  local i ext= home="$WORK/data-r/browser/chromium/Default"; mkdir -p "$home"
  for i in 1 2 3; do mkdir -p "$WORK/pin$i"; echo "{\"manifest_version\":3,\"name\":\"Pin $i\",\"version\":\"1\",\"action\":{}}" > "$WORK/pin$i/manifest.json"; ext+="${ext:+,}$WORK/pin$i"; done
  # An extension's id comes from its folder's name.
  python3 -c '
import hashlib,json,os,sys
print(json.dumps({"extensions":{"pinned_extensions":["".join(chr(97+int(c,16)) for c in hashlib.sha256(os.path.realpath(p).encode()).hexdigest()[:32]) for p in sys.argv[1].split(",")]}}))' "$ext" > "$home/Preferences"
  cat > "$WORK/load" <<C
p=\$(pgrep -P "\$(cat '$WORK/pid')" -x browser-chromiu)
t=\$(grep -l '^CrBrowserMain' /proc/\$p/task/*/comm | cut -d/ -f5 | head -1)
s() { sed 's/.*) //' /proc/\$p/task/\$t/stat | awk '{print \$12+\$13}'; }
a=\$(s); sleep 2; b=\$(s); echo \$(((b - a) / 2)) >> '$WORK/loads'
C
  go r plain "until 15 daily loaded; wait 3500; do @/load; wait 2300; ctrl 20; wait 1500; do @/load; wait 2300" $U/daily.html --load-extension="$ext"
  check "at rest with extensions: no load (page on screen, page hidden)" "$(awk '{print ($1 < 8) ? "quiet" : "busy " $1 "%"}' "$WORK/loads" | paste -sd' ')" "quiet quiet"
}
# Programs: Chromium would have Google judge them (address, name and checksum of the file), and keep them back meanwhile.
programs() {
  mkdir -p "$WORK/release"; (cd "$WORK/release" && for f in setup.exe tool.deb run.sh app.dmg one.jar; do { printf 'MZ'; head -c 300000 /dev/urandom; } > $f; done; mkdir in; cp setup.exe in/; bsdtar -caf all.zip in/setup.exe)
  go a plain "served 15 /programs.html; wait 1200; $(y=150; for f in setup.exe tool.deb run.sh app.dmg one.jar all.zip; do echo -n "move 60 $y; click; exists 5 @/downloads/$f; wait 200; "; y=$((y + 100)); done) wait 6000; ctrl 16; gone 8" $U/programs.html
  check "programs are saved at once" "$(ls "$WORK/downloads" | paste -sd' ')" "all.zip app.dmg one.jar run.sh setup.exe tool.deb"
}
# A start with one of Chromium's switches and no address: a new tab, not a search for the switch.
switches() {
  go a plain "wait 2500; shot @/start.raw; $bye" --force-dark-mode
  check "a switch is not an address" "$(python3 "$K/screen.py" text "$WORK/start.raw" 8 8 200 34 | grep -ci 'new *tab')" 1
}
# A page that has the microphone: what is said to it stays between the two of them. (The names lead nowhere: nothing leaves this computer.)
speech() {
  go a plain "until 20 ^speech; wait 700; move 240 160; click; wait 1200; move 309 234; click; until 8 ^mic; wait 300; move 650 160; click; until 8 ^speech:; wait 4000; $bye" $U/speech.html --use-fake-device-for-media-stream "--host-resolver-rules=MAP * ~NOTFOUND, EXCLUDE *.localhost, EXCLUDE 127.0.0.1"
  check "speech recognition is not there, the rest is" "$(grep -E '^(speech|mic)' "$WORK/log" | paste -sd'|')" "speech page; reading aloud there|mic: got|speech: not there"
}
# Whatever in Chromium might turn to Google: a page in another language, its own AI, menus over all sorts of things. at_home judges.
asks() {
  go a plain "until 20 ^asks page; wait 700; move 270 145; click; until 50 ^asks done; wait 500; shot @/asks.raw; move 120 230; rclick; wait 700; shot @/asks1.raw; key 1; wait 300; move 300 240; click; wait 300; rclick; wait 700; shot @/asks2.raw; key 1; wait 300; move 100 420; click; click; wait 300; rclick; wait 700; shot @/asks3.raw; key 1; wait 6000; $bye" $U/asks.html
  check "it was asked for everything" "$(count '^asks (done|page|place: refused|push: not there)')" 4
}
traffic() {
  mkdir -p "$WORK/data-g/browser"; cp -r "$WORK/data-a/browser/filters" "$WORK/data-g/browser/"
  go g plain "wait 4500; move 260 160; click; type a@b.pl; wait 3000; ctrl 38; wait 300; type example.com; key 28; wait 115000" $U/login.html --log-net-log="$WORK/net.json"
  local out; out=$(python3 "$K/netlog.py" "$WORK/net.json"); grep -q example.com <<< "$out" || out+=" the visit to example.com is not in the log"
  check "background traffic" "$(grep -v '^[0-9]* GET https\?://example.com/' <<< "$out" | tr '\n' ' ')" ""
}
typing() { local -x SETTLE=4 NO_NETLOG=1;   # measures time: only when nothing else runs
  local T; T=$({ echo "wait 5000; move 300 392; click; wait 500"; for i in $(seq 44); do echo "time click click 290 382 16 16"; done; echo "move 800 392; click; wait 300"; for i in $(seq 22); do echo "time key 45 600 250 200 280; time key 14 600 250 200 280"; done; } | tr '\n' ';')
  for i in 1 2 3; do go a http "$T" $U/test.html; cp "$WORK/run.txt" "$WORK/kit-lat-$i.txt"; done; python3 "$K/latency.py" "$WORK/kit-lat-"
}
new="$new password quitting extension"; long="$long traffic password rules extension no_https unsaved"
regress_jobs="trackers sockets rules boxes third download programs speech asks switches no_https menu fullscreen quitting password unsaved dark light extension at_rest"
no_crashes() { check "no crashes" "$(coredumpctl list --since "$since" --no-pager 2>/dev/null | grep -cF -e "$B" -e gecko/engine -e browser-ladybird)" 0; }
regress_sheet() { sheet 1100 no_https/s1 menu/s2 extension/s3 extension/s4; mv "$WORK/sheet.png" "$WORK/regress.png"; echo "Look at $WORK/regress.png: no-https question, context menu, popup, opened tab."; }
[ "${BASH_SOURCE[0]}" = "$0" ] || return 0
rm -rf "$WORK"/data-*
if [ "$1" = quick ]; then together $regress_jobs; else together traffic $regress_jobs; together typing; fi
no_crashes; regress_sheet; echo "$fails failed."; exit "$fails"
