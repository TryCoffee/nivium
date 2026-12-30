#!/bin/bash
# What blocking does beyond "no", in Chromium and Gecko: something harmless in place of what is blocked, a warning before harmful
# pages, pop-up ads closed, links by way of a tracker straightened, limits on what a page loads, the wish not to be tracked.
# usage: [WORK=dir] [B=browser] [JOBS=n] shields.sh
. "$(dirname "$(realpath "${BASH_SOURCE[0]}")")/lib.sh"
bye="ctrl 16; gone 8"
shield_rules='https_only = false\nown_rules = ["||ads.invalid^", "||ads.invalid/noop.js$script,redirect=noopjs", "||ads.invalid/data.json$xhr,redirect=noopjson", "||ads.localhost^", "||ads.localhost^*/ima.js$script,redirect=google-ima3", "||ads.localhost^*/noop.js$script,redirect=noopjs", "||ads.localhost^*.gif$image,redirect=1x1.gif", "||ads.localhost^*/frame.html$frame,redirect=noopframe", "||ads.localhost^*/data.json$xhr,redirect-rule=noopjson", "||ads.localhost^*/bare.js$script,redirect=noopjs", "@@||ads.localhost^*/bare.js$script,redirect-rule", "/picture.svg?same$image,strict1p", "/picture.svg?other$image,strict3p", "/nothing-here/own.js$script,strict1p", "/nothing-here/own.js$script,redirect-rule=noopjs", "#@#.ad-wrapper", "||t.other.localhost^", "||stars.localhost^", "@@||t.stars.localhost^$domain=sub.news.localhost", "||in.frames.localhost^$websocket", "||scam.localhost^$document,reason=malicious", "||hop.localhost^$doc,reason=tracker", "||pop.localhost^$popup", "||sub.news.localhost^$csp=media-src '"'none'"'"]\n'
shields() { # shields ENGINE: all that needs no click
  config shields "default_engine = \"$1\"\n$shield_rules"; WHO="$1: "; local r='^(shield |server got gpc)'
  go a shields "wait 4000; $bye" $U/ok.js   # the rules are read anew
  go a shields "until 15 21x $r; wait 700; shot @/page.raw; $bye" $U/shields.html
  told() { grep -aom1 "^shield $1=.*" "$WORK/log" | cut -d= -f2-; }
  check "an ad script does nothing, but is there" "$(told script)/$(told 'script for all to read')" "function/came"; check "what has nothing in its place is missing" "$(told 'blocked script')" failed
  check "nor what a rule wants nothing in place of" "$(told 'bare script')" failed; check "rules for the very same server, or any other" "$(told 'by server')" "failed came came failed"; check "a stand-in there, too" "$(told 'own script')" came
  check "a rule for one server of a site" "$(told 'one server')" failed; check "and one that lets a server through, also what is sent there" "$(told 'let through')/$(told posted)" came/came; check "sockets" "$(told socket)/$(times 'server got socket')" failed/0
  check "no list hides what another shows everywhere" "$(told box)" shown
  check "a picture, a frame" "$(told picture)/$(told frame)" "1x1/came"; check "data" "$(told fetch)/$(told 'fetch with cookies')/$(told request)" "{}/{}/200 {}"
  check "nothing came from the server" "$(times 'server was asked for')" 0
  check "what the page may not load" "$(told limits)/$(told sound)" "media-src enforce/refused"
  check "the wish not to be tracked" "$(told wish)/$(grep -ac 'header=1$' "$WORK/log")/$(has 'asked first')" "true inherited/2/no"
}
# Ads in tabs of their own, opened by a click: gone at once, or as soon as they turn out to be one; other tabs stay. The shield
# says so, and opens one if asked to.
popads() {
  config shields "default_engine = \"$1\"\n$shield_rules"; WHO="$1: "
  go a shields "wait 4000; $bye" $U/ok.js
  go a shields "until 15 21x ^(shield |server got gpc); wait 500; move 60 300; click; wait 1200; move 60 380; click; wait 1500; shot @/two.raw; $(mark asked); $shield; wait 700; shot @/menu.raw; tap 1600 90 960 500 Open; until 8 ^here pop; wait 700; shot @/open.raw; ctrl 17; wait 700; move 60 460; click; until 8 ^here sub; wait 700; shot @/fine.raw; $bye" $U/shields.html
  check "ads that a click opens do not stay" "$(sed '/^mark asked/,$d' "$WORK/log" | grep -c '^here pop.*?ad')" 0
  check "one opens when asked for, and other tabs do" "$(grep -a '^here' "$WORK/log" | tail -2 | paste -sd'|')" "here pop.localhost?ad|here sub.news.localhost?fine"
}
# A page that a list calls harmful: a warning instead, before anything is asked of its server; it opens if one insists.
harm() {
  config shields "default_engine = \"$1\"\n$shield_rules"; WHO="$1: "
  go a shields "wait 4000; $bye" $U/ok.js
  local back="tap 800 500 960 500 Open anyway +106; wait 1500"   # OCR does not find white on blue: next to it
  go a shields "served 15 /shields.html; wait 3500; move 100 135; click; wait 1500; shot @/warned.raw; $back; shot @/back.raw; ctrl 38; type scam.localhost:$PORT/here.html?page; key 28; wait 1500; shot @/typed.raw; $back; shot @/back2.raw; $(mark back); move 100 135; click; wait 1200; tap 800 500 960 500 Open anyway; until 8 ^here scam; wait 700; shot @/anyway.raw; $bye" $U/shields.html
  check "a harmful page: a warning, and back to the page before" "$(sed '/^mark back/,$d' "$WORK/log" | grep -c '^here scam')" 0
  [ "$1" = Ladybird ] || check "its server is not asked before" "$(grep -ac 'here.html?page' "$WORK/log.served")" 1
  check "it opens when asked for" "$(has 'here scam.localhost?page')" yes
  go a shields "wait 3000; shot @/hop.raw; $bye" http://hop.localhost:$PORT/here.html?hop; check "a mere tracker is called that" "$(python3 "$K/screen.py" text "$WORK/hop.raw" 800 600 960 200 | grep -o 'on a list of trackers') $(times 'here hop')" "on a list of trackers 0"
  # With so many rules more, the page would be quicker than they are, if it did not wait.
  seq -f '||x%.0f.invalid^' 400000 >> "$WORK/data-a/browser/filters/easylist.txt"
  go a shields "wait 3000; shot @/given.raw; $back; shot @/none.raw; $bye" http://scam.localhost:$PORT/here.html?given; check "nor does it open at the start" "$(times 'here scam')" 0
}
shield='move 2476 64; click'
cr_popads() { popads Chromium; }
gk_popads() { popads Gecko; }
cr_harm() { harm Chromium; }
gk_harm() { harm Gecko; }
lb_harm() { # a short path: see cookies_stay in engines.sh
  local kept=$WORK WORK="${XDG_RUNTIME_DIR:-/tmp}/ns-$BASHPID"; mkdir -p "$WORK"; cp -r "$kept/data-a" "$WORK"; configs; serve; harm Ladybird; unserve
  mv "$WORK"/*.raw "$kept"; cat "$WORK/log" > "$kept/log"; rm -rf "${WORK:?}"
}
# What is blocked is not even looked up, nor when something stands in for it, at the first time or later. (Chromium never gets that far.)
gk_lookup() {
  config shields "default_engine = \"Gecko\"\n$shield_rules"; local seen=$WORK/data-a/browser/gecko/looked-up
  go a shields "wait 4000; $bye" $U/ok.js
  MOZ_LOG=sync,nsHostResolver:5 MOZ_LOG_FILE=$seen go a shields "until 15 1x ^lookup end; wait 300; $bye" $U/lookup.html
  check "Gecko: something stands in, each time" "$(grep -acE '^lookup (script .=came|fetch .=\{\})$' "$WORK/log")" 6
  check "Gecko: the address of what is blocked is not looked up" "$(cat "$seen"* | grep -oE 'getaddrinfo for host \[[a-z]+\.invalid' | sort -u)" "getaddrinfo for host [seen.invalid"
}
# A tracker behind another name (www.wikipedia.org is dyna.wikimedia.org; Chromium: `sockets` in regress.sh), told by the lookup
# that the request needs anyway.
gk_names() {
  local r='https_only = false\ndefault_engine = "Gecko"\nown_rules = ["||dyna.wikimedia.org^$important"' seen="until 20 1x ^picture; until 10 1x ^other script; wait 300; $bye"
  config names "$r]\n"; config named "$r, \"@@||www.wikipedia.org^\$cname\"]\n"; local dns=$WORK/data-a/browser/gecko/looked-up
  go a names "wait 4000; $bye" $U/ok.js; MOZ_LOG=sync,nsHostResolver:5 MOZ_LOG_FILE=$dns go a names "$seen" $U/sockets.html
  check "Gecko: a tracker behind another name blocked, other scripts not" "$(has 'picture by another name=blocked') $(has 'other script=LOADED')" "yes yes"
  check "Gecko: names are looked up once" "$(cat "$dns"* | grep -oE 'No usable record in cache for host \[(www.wikipedia.org|code.jquery.com)\] type 0' | sort | uniq -c | awk '{printf "%s ", $1}')" "1 1 "
  go a named "wait 4000; $bye" $U/ok.js; go a named "$seen" $U/sockets.html
  check "Gecko: a list may say that another name does not matter" "$(has 'picture by another name=LOADED')" yes
}
cr_shields() { shields Chromium; }
gk_shields() { shields Gecko; }
shields_jobs="gk_lookup gk_names cr_shields gk_shields cr_popads gk_popads cr_harm gk_harm lb_harm"
if [ "${BASH_SOURCE[0]}" = "$0" ]; then together $shields_jobs; check "no crashes" "$(coredumpctl list --since "@$KIT_START" --no-pager 2>/dev/null | grep -cE 'gecko|ladybird|browser')" 0; echo "$fails failed, after $SECONDS s."; exit "$fails"; fi
