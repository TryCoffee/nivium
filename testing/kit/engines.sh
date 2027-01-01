#!/bin/bash
# Gecko and Ladybird, the engines that run as helpers: what each can do, in normal and private tabs.
# usage: [WORK=dir] [B=browser] [JOBS=n] engines.sh. Exit code: how many failed.
. "$(dirname "$(realpath "${BASH_SOURCE[0]}")")/lib.sh"
engines_jobs="ask_click site_change gk_site_change gk_trackers gk_boxes gk_foreign gk_rules gk_address gk_kept gk_private gk_fullscreen gk_download gk_dialogs gk_find gk_signin gk_password gk_media gk_media_frame gk_notify gk_login gk_print gk_save gk_tools gk_protected cr_protected cr_protected_no visits gk_again still_chromium still_gecko outside gk_outside gk_certificate gk_extension held held_lady plain plain_lady back back_lady gk_size gk_size_glass gk_still size size_lady gk_scaled gk_scaled_glass scaled scaled_lady gk_sharp gk_sharp_glass sharp sharp_lady gk_odd odd gk_drag_size gk_storm gk_finger lady_finger keys_all keys_lady gk_use use use_lady lady_kept lady_private"
# Every run ends by quitting: killed with the browser, Gecko aborts, which counts as a crash.
bye="ctrl 16; gone 8"
S() { python3 "$K/screen.py" "$@"; }
gk_trackers() { go a gecko "until 20 11x =(blocked|LOADED)$; wait 300; $bye" $U/trackers.html; check "Gecko: trackers blocked, also in workers and frames" "$(count '=blocked')" 9; check "Gecko: other scripts load" "$(has 'jquery)=LOADED') $(has 'own script=LOADED')" "yes yes"; }
gk_boxes() { go a gecko "until 20 5x ^(at load|added later|class changed later|normal text|in a frame)=; wait 300; $bye" $U/hide.html; check "Gecko: ad boxes hidden" "$(count '=hidden') $(has 'normal text=SHOWN')" "4 yes"; }
gk_foreign() { go a gecko "until 20 7x ^(own|third-party|server got) ; wait 300; $bye" $U/third.html; check "Gecko: foreign cookies and storage blocked" "$(has 'after=none') $(has 'third-party storage=blocked') $(has 'got -frame=none') $(has 'own=1')" "yes yes yes yes"; }
gk_rules() {
  local s=sub.news.localhost; config rules "default_engine = \"Gecko\"\nhttps_only = false\nown_rules = [\"$s##.card:has-text(Sponsored)\", \"$s##.mark:upward(2)\", '$s##.card:matches-attr(\"data-kind\"=\"/^promo-/\")', \"$s##.gone:remove()\", \"$s##.loud:style(color: red)\", \"$s##.plain\"]\n"
  go a rules "wait 1500; $bye" $U/ok.js; go a rules "until 20 9x ^rule ; wait 300; $bye" $U/rules.html; check "Gecko: the user's own rules" "$(count 'text=hidden|other=shown|upward=hidden|attribute=hidden|remove=removed|css=hidden|changed=hidden|back=shown|style=rgb.255, 0, 0')" 9
}
# Tracking codes in addresses: typed, by a link's address of the same site, in a frame; what the server is asked for.
gk_address() {
  local s=sub.news.localhost; config codes "default_engine = \"Gecko\"\nhttps_only = false\nown_rules = [\"||$s^\$removeparam=utm_source\", \"||$s^\$removeparam=zz_a\", \"||$s^\$removeparam=zz_b\"]\n"
  go a codes "wait 1500; $bye" $U/ok.js; go a codes "until 20 ^codes framed; wait 300; $bye" "$U/codes.html?utm_source=mail&keep=1"
  check "Gecko: tracking codes taken out of addresses, before the server sees them" "$(grep codes.html "$WORK/log.served" | paste -sd'|')" "/codes.html?keep=1|/codes.html?next=2|/codes.html?frame"
  check "Gecko: the page sees its clean address" "$(grep '^codes' "$WORK/log" | paste -sd'|')" "codes ?keep=1|codes ?next=2|codes framed"
}
# cookies_stay ENGINE NAME: cookies stay over a restart, and nothing is left running.
cookies_stay() {
  # Ladybird puts sockets in its data folder, whose whole path may have 107 characters.
  local WORK="${XDG_RUNTIME_DIR:-/tmp}/nk-$BASHPID"; mkdir -p "$WORK"; configs; serve
  go q $1 "until 20 cookie before=; wait 800; ctrl 16; gone 8" $U/cookie.html; check "$2: nothing left after quitting" "$(wc -l < "$WORK/left")" 0
  go q $1 "until 20 ^cookie before=; $bye" $U/cookie.html; check "$2: cookie kept over a restart" "$(has 'before=keep=1')" yes; unserve; rm -rf "${WORK:?}"
}
gk_kept() { cookies_stay gecko Gecko; }; lady_kept() { cookies_stay lady Ladybird; }
# private ENGINE NAME: a private tab opens the page, and leaves nothing on disk.
private_tab() {
  go q $1 "wait 1500; ctrlshift 49; wait 700; type $U/cookie.html; key 28; until 20 cookie before=; wait 800; ctrl 16; gone 8"; check "$2: private tabs work" "$(has 'cookie before=none')" yes
  check "$2: private tabs leave nothing" "$(find "$WORK/data-q/browser/${2,,}" -type f 2>/dev/null | wc -l)" 0
}
gk_private() { private_tab gecko Gecko; }; lady_private() { private_tab lady Ladybird; }
gk_fullscreen() {
  go a gecko "until 20 starts; wait 900; move 100 135; click; until 5 became 1440; wait 300; key 1; until 5 became 1[0-3]; wait 300; $bye" $U/full.html; check "Gecko: fullscreen and back" "$(count '(became|starts) 1440') $(awk 'END{print $3 < 1440}' "$WORK/log")" "1 1"
  go a gecko "until 20 starts; wait 700; move 100 240; click; until 5 became 1440; wait 300; key 1; until 5 became [5-9]; wait 300; $bye" $U/fullframe.html; check "Gecko: fullscreen from another site's frame" "$(count 'became 1440') $(awk 'END{print $3 < 1440}' "$WORK/log")" "1 1"
}
gk_download() { go a gecko "served 20 /links.html; wait 1200; move 100 345; click; exists 8 @/downloads/report.pdf; wait 500; shot @/g1.raw; $bye" $U/links.html; check "Gecko: download" "$(stat -c '%n %s' "$WORK"/downloads/* | sed 's|.*/||')" "report.pdf 200000"; }
gk_dialogs() {
  go a gecko "until 20 dialogs ready; wait 700; move 80 130; click; wait 700; shot @/g2.raw; key 28; until 3 ^confirm; move 80 210; click; wait 600; key 28; until 3 ^prompt; move 60 610; click; wait 600; shot @/g3.raw; key 108; key 28; until 3 ^chosen; move 60 450; click; served 5 /links.html; $bye" $U/gecko.html
  check "Gecko: dialogs and dropdown" "$(has 'confirm true') $(has 'prompt Ada') $(has 'chosen Four')" "yes yes yes"; check "Gecko: says it is Firefox's engine" "$(count 'ready rv:[0-9.]+\) Gecko/20100101 Firefox/[0-9.]+$')" 1
}
gk_find() { go a gecko "until 20 daily loaded; wait 700; ctrl 33; wait 400; type plain words; wait 900; shot @/g4.raw; key 1; wait 300; $bye" $U/daily.html; }
# A site whose sign-in is a window of another site: it answers the site that opened it, and closes itself. A plain link's page knows nothing of its opener.
gk_signin() {
  go a gecko "until 20 ^shop ready; wait 700; move 100 135; click; until 10 ^popup opened; wait 900; click; until 5 ^window closed; wait 700; move 100 375; click; until 5 ^written; wait 700; ctrl 17; wait 700; move 100 215; click; until 8 ^plain opened; wait 300; $bye" $U/signin.html
  check "Gecko: sign-in windows" "$(paste -sd'|' "$WORK/log")" "shop ready|window given|popup opened, opener true|shop heard token from its window|window closed|written written|plain opened, opener false"
}
# Camera and microphone (made up by the engine): asked for, refused and given, asked again from the list behind the lock, kept
# over a restart; the tab shows a red mark while they are in use. Browsers connect to each other without a question.
gk_media() {
  local profile="$WORK/data-a/browser/gecko/profile" m; mkdir -p "$profile"; echo 'user_pref("media.navigator.streams.fake", true);' > "$profile/user.js"
  go a gecko "until 20 ^peers; wait 700; move 650 160; click; wait 1200; move 240 234; click; until 5 ^mic; move 650 160; click; until 5 2x ^mic; move 196 66; click; wait 700; move 314 147; click; wait 500; key 1; wait 300; move 650 160; click; wait 1200; move 309 234; click; until 5 3x ^mic; wait 700; shot @/on.raw; move 955 160; click; until 5 ^stopped; wait 700; shot @/off.raw; $bye" $U/media.html
  check "Gecko: browsers connect to each other" "$(has 'peers: hello')" yes
  check "Gecko: microphone refused, not asked twice, asked again, given" "$(grep '^mic' "$WORK/log" | paste -sd'|')" "mic: NotAllowedError; prompt denied|mic: NotAllowedError; prompt denied|mic: got audio live; prompt granted"
  for m in on off; do echo "$m $(python3 "$K/screen.py" near "$WORK/$m.raw" 25 24 red:C8323C orange:B8630A)"; done > "$WORK/mark"
  check "Gecko: a mark while the page records" "$(paste -sd' ' "$WORK/mark")" "on red off orange"
  go a gecko "until 20 ^peers; wait 700; move 240 160; click; wait 1200; move 309 234; click; until 8 ^picture; wait 300; $bye" $U/media.html
  check "Gecko: the answer is kept, the camera asked for on its own" "$(has 'loaded; prompt granted') $(has 'both: got audio live, video live; granted granted') $(has 'picture there')" "yes yes yes"
}
# A frame of another site: only where the page lets it, in the page's name.
gk_media_frame() {
  local profile="$WORK/data-a/browser/gecko/profile"; mkdir -p "$profile"; echo 'user_pref("media.navigator.streams.fake", true);' > "$profile/user.js"
  go a gecko "until 20 2x peers; wait 700; move 650 380; click; until 5 ^not mic; move 650 160; click; wait 1200; shot @/ask.raw; move 309 234; click; until 5 ^let mic; wait 300; $bye" $U/mediaframe.html
  check "Gecko: a frame may ask only where the page lets it" "$(grep mic: "$WORK/log" | paste -sd'|')" "not mic: NotAllowedError; denied denied|let mic: got audio live; denied granted"
  go a gecko "until 20 ^peers; $bye" $U/media.html; check "Gecko: and it asks in the page's name" "$(has 'loaded; prompt granted')" yes
}
# Notifications: only after a click, asked for, shown by the desktop (a stand-in for it, which clicks on each after a second)
# with the site's name and no formatting of the page's; the click reaches the page, or its worker, and brings the tab forward.
gk_notify() {
  { echo '#!/bin/bash'; echo "python3 '$K/notifier.py' '$WORK/shown' > '$WORK/notifier.out' 2>&1 & sleep .5"; } > "$WORK/key"; chmod +x "$WORK/key"; local -x BEFORE="$WORK/key"
  go a gecko "until 20 ^unasked; wait 500; move 190 160; click; wait 1200; move 309 234; click; until 5 ^asked; move 498 160; click; until 5 heard click; move 806 160; click; until 5 heard close; move 498 160; click; until 5 2x heard show; ctrl 20; until 5 2x heard click; wait 700; move 1115 160; click; until 8 ^worker heard; wait 300; $bye" $U/notify.html
  check "Gecko: notifications: no question without a click, then shown, clicked, closed" "$(paste -sd'|' "$WORK/log")" "notify loaded; default|unasked: default|asked: granted|page heard show|page heard click|page heard close|page heard show|page heard click|worker showed it|worker heard click"
  check "Gecko: what the desktop is asked to show" "$(sed -n 1p "$WORK/shown" | sed 's/:[0-9]*\\n/ - /'; grep -c '^closed [13]' "$WORK/shown")" "Nivium: A <b>title</b>: sub.news.localhost - 1 &lt; 2 &amp; so on; picture 128x128
2"
}
# A login that the server itself asks for: wrong, asked again without an offer to save that, right, saved; after a restart it is
# filled in, and Enter is enough. Escape: the page the server has for those without a login.
gk_login() {
  go a gecko "until 20 ^locked; wait 900; type ada; key 15; wait 200; type wrong; wait 200; key 28; until 5 locked: wrong; wait 900; shot @/again.raw; type ada; key 28; wait 300; type opensesame; key 28; until 5 locked: right; wait 900; move 351 219; click; wait 900; $bye" "$U/locked?a"
  check "Gecko: a server's login: wrong, asked again, right" "$(paste -sd'|' "$WORK/log")" "locked: nothing|locked: wrong|locked: right"
  check "Gecko: a wrong one is not offered for saving, the box names the server" "$(python3 "$K/screen.py" many "$WORK/again.raw" "Save the password" 0 90 900 400) $(python3 "$K/screen.py" text "$WORK/again.raw" 1080 126 380 26 | grep -o 'Log in to http')" "0 Log in to http"
  go a gecko "until 20 ^locked; wait 900; key 28; until 5 locked: right; wait 600; $bye" "$U/locked?a"; check "Gecko: the saved login is filled in" "$(paste -sd'|' "$WORK/log")" "locked: nothing|locked: right"
  go a gecko "until 20 ^locked; wait 900; key 1; wait 900; shot @/out.raw; $bye" "$U/locked?a"; check "Gecko: a server's login cancelled" "$(python3 "$K/screen.py" text "$WORK/out.raw" 0 90 400 120 | grep -o outside) $(times locked)" "outside 1"
}
# Printing, with a stand-in for the desktop's dialog: the page's own print (it waits, and what is printed is the page as it was),
# Ctrl+P, a page that keeps that key for itself, and a user who changes their mind.
portal() { mkdir -p "$WORK/$1"; printf '#!/bin/bash\npython3 "%s" "%s" %s > "%s/out" 2>&1 & sleep .7\n' "$K/portal.py" "$WORK/$1" "$2" "$WORK/$1" > "$WORK/$1/start"; chmod +x "$WORK/$1/start"; BEFORE="$WORK/$1/start"; }
# What the engine asks by itself: send a form again (no, then yes), upload a folder.
gk_again() {
  local -x BEFORE; portal desk; mkdir -p "$WORK/desk/chosen/in"; echo 1 > "$WORK/desk/chosen/one.txt"; echo 2 > "$WORK/desk/chosen/in/two.txt"
  go a gecko "until 20 ^again loaded; wait 800; move 180 165; click; wait 2000; ctrl 19; wait 1200; shot @/ga1.raw; key 1; wait 1500; ctrl 19; wait 1200; key 28; wait 2000; move 75 243; click; wait 2000; shot @/ga2.raw; key 28; until 6 ^again files; $bye" $U/again.html
  check "Gecko: a form's page is loaded again if the user agrees" "$(paste -sd'|' "$WORK/log.served")" "/again.html|POST /again.html|POST /again.html"
  check "Gecko: a folder is uploaded" "$(grep files "$WORK/log")" "again files chosen/in/two.txt,chosen/one.txt"
}
# What was typed does not become a page: no content, a download, stopped, the user stays. The address must be the page's again.
still() {
  config still "https_only = false\nrestore_tabs = true\ndefault_engine = \"$1\"\n"
  saved() { echo "cp '$WORK/data-a/browser/session.json' '$WORK/still.$1'" > "$WORK/save$1"; echo "wait 4500; do @/save$1"; }
  typed() { echo "ctrl 38; wait 300; type ${U#http://}/$1; key 28; wait 1200"; }
  go a still "until 20 a loaded; wait 800; $(typed nothing); $(saved 1); $(typed dl/small); $(saved 2); $(typed hang); move 86 65; click; wait 300; $(saved 3)
    ; move 300 160; click; type a; wait 500; $(typed ok.html); key 1; $(saved 4); ctrl 16; wait 1200; key 28; gone 8" "$U/unsaved.html"
  check "$1: the address is the page's again after: no content, a download, stopped, stayed" "$(for i in 1 2 3 4; do python3 -c 'import json, sys; print(json.load(open(sys.argv[1]))["windows"][0][0]["url"].split("/")[-1])' "$WORK/still.$i"; done | paste -sd' ')" "unsaved.html unsaved.html unsaved.html unsaved.html"
}
still_chromium() { still Chromium; }
still_gecko() { still Gecko; }
gk_save() {   # with what belongs to it; not if the page wants the key, or the user does not
  local -x BEFORE; portal desk
  go a gecko "until 20 ^save loaded; wait 900; move 300 500; click; wait 300; ctrl 31; exists 10 @/desk/keep_this_files; wait 1200; shot @/gs1.raw; $bye" $U/save.html
  check "Gecko: a page is saved as it is now, with its picture and style" "$(cd "$WORK/desk"; ls -d *.html; ls *_files | sed 's/_.*\././' | paste -sd,; grep -o 'as it is now</p>\|_files/[a-z]*' *.html | paste -sd,)" $'keep_this.html\npicture.svg,save.css\n_files/save,_files/picture,as it is now</p>'
  go a gecko "until 20 ^save loaded; wait 900; move 300 500; click; wait 300; ctrl 31; until 5 its own; wait 1500; $bye" "$U/save.html?own"; portal refused refuse
  go a gecko "until 20 ^save loaded; wait 900; move 300 500; click; wait 300; ctrl 31; wait 2500; $bye" $U/save.html
  check "Gecko: not saved if the page wants the key, or the user does not want to" "$(ls "$WORK/desk" | grep -c html) $(ls "$WORK/refused" | grep -c html) $(ls "$WORK/downloads" | wc -l)" "1 0 0"
}
# Firefox's developer tools: F12, the console, their menu (closed, and docked by), "Inspect", another page and a reload meanwhile, a
# second tab closed with its tools open; at the end the browser quits with tools open.
# Protected media, with the real Widevine (needs the internet: 20 MB from Google, a clip and its licence). A page that looks for
# it as it loads gets "no" at once and a button in the address bar; a click in the page brings the question. Refused, given
# back, allowed: downloaded, loaded again, plays. After a restart the site plays at once, another one is asked for, and so is
# each in a private tab, which uses the same download. Switched off, all of it is deleted. No download: the page stays, and the browser says so.
gk_protected() {
  local p="$WORK/data-a/browser/gecko/profile" other="http://other.localhost:$PORT/protected.html" m
  config never 'default_engine = "Gecko"\ndrm = "Never"\n'
  go a gecko "until 20 ^refused; wait 1200; shot @/quiet.raw; move 2369 65; click; wait 1300; shot @/asks.raw; move 240 274; click; wait 500; key 63; until 10 2x ^refused; wait 900; shot @/blocked.raw; move 150 140; click; until 5 3x ^refused; wait 1300; shot @/still.raw; move 196 66; click; wait 700; move 314 147; click; wait 500; key 1; wait 300; move 150 140; click; until 5 4x ^refused; wait 1300; move 309 274; click; until 40 ^plays; wait 300; $bye" "$U/protected.html?load"
  check "Gecko: protected media: told no at once, asked, refused, given" "$(grep -v ^ready "$WORK/log" | sed 's/usable.*/usable/' | paste -sd'|')" "refused NotSupportedError at once|refused NotSupportedError at once|refused NotSupportedError at once|refused NotSupportedError at once|access|key usable|plays"
  for m in quiet blocked; do echo "$m $(python3 "$K/screen.py" near "$WORK/$m.raw" 2424 60 button:DBDFEC none:ECEEF1)"; done > "$WORK/mark"
  check "Gecko: a button for it in the address bar, gone once refused" "$(paste -sd' ' "$WORK/mark")" "quiet button blocked none"
  go a gecko "until 20 ^plays; ctrl 38; wait 300; type ${other#http://}; key 28; until 20 2x ^ready; wait 900; move 150 140; click; until 5 ^refused; wait 1300; shot @/other.raw; move 309 234; click; until 10 3x ^ready; wait 900; move 150 140; click; until 15 2x ^plays; $bye" "$U/protected.html?load"
  check "Gecko: after a restart it plays, another site has to ask" "$(count ^plays) $(count ^refused)" "2 1"
  go a gecko "served 20 /plain.html; wait 1200; ctrlshift 49; wait 1500; type ${other#http://}; key 28; until 20 ^ready; wait 900; move 150 140; click; until 5 ^refused; wait 1300; shot @/private.raw; move 309 234; click; until 10 2x ^ready; wait 900; move 150 140; click; until 15 ^plays; $bye" $U/plain.html
  check "Gecko: private tabs ask again" "$(count ^plays) $(count ^refused)" "1 1"
  check "Gecko: one Widevine for all" "$(ls "$p/gmp-widevinecdm" | wc -l) $(find "$WORK/data-a" -name libwidevinecdm.so | wc -l)" "1 1"
  go a never "until 20 ^refused; wait 1500; shot @/off.raw; $bye" "$U/protected.html?load"
  check "Gecko: switched off: no button, Widevine and what it kept deleted" "$(python3 "$K/screen.py" near "$WORK/off.raw" 2424 60 button:DBDFEC none:ECEEF1) $(ls -d "$p/gmp" "$p/gmp-widevinecdm" 2>/dev/null | wc -l) $(grep -c gmp-widevine "$p/prefs.js")" "none 0 0"
  go a gecko "until 20 ^refused; wait 1200; move 2369 65; click; wait 1300; move 309 274; click; until 40 ^plays; wait 300; $bye" "$U/protected.html?form"
  check "Gecko: a page that came from a form: loaded again without sending it twice" "$(grep -c '^POST ' "$WORK/log.served") $(count ^plays)" "1 1"
  mkdir -p "$WORK/data-b/browser/gecko/profile"; printf 'user_pref("media.gmp-manager.url", "https://127.0.0.1:9/");\nuser_pref("media.gmp-manager.allowLocalSources", false);\n' > "$WORK/data-b/browser/gecko/profile/user.js"
  go b gecko "until 20 ^ready; wait 700; move 150 140; click; until 5 ^refused; wait 1300; move 309 274; click; wait 2500; shot @/failed.raw; key 28; wait 500; move 150 140; click; until 5 2x ^refused; $bye" $U/protected.html
  check "Gecko: no download, no reload" "$(count ^ready)" 1
}
gk_tools() {
  local F12="key 88" ESC="key 1" ENTER="key 28" menu="move 2520 654; wait 300; click; wait 1200"
  go a gecko "until 20 ^tools loaded; wait 900; $F12; until 15 ^tools is part; wait 2500; move 170 654; click; wait 1500; type rep(document.title+6*7); $ENTER; until 5 tools42
    ; $menu; shot @/menu.raw; $ESC; wait 600; shot @/closed.raw; $F12; until 8 ^tools is whole; wait 500
    ; move 200 200; rclick; wait 700; tap 200 200 400 300 Inspect; until 12 2x ^tools is part; wait 2500; $ESC; wait 1500; type rep(\$0.id); $ENTER; until 8 ^tools me
    ; ctrl 38; wait 300; type ${U#http://}/tools.html?2; $ENTER; until 12 loaded part; wait 1500; ctrl 19; until 12 2x loaded part; wait 1500
    ; ctrl 20; wait 900; type ${U#http://}/tools.html?3; $ENTER; until 12 2x loaded whole; wait 900; $F12; until 12 3x ^tools is part; wait 2000; ctrl 17; wait 1500
    ; $F12; until 8 2x ^tools is whole; wait 500; $F12; until 12 4x ^tools is part; wait 1500; $menu; move 2400 723; click; wait 2000; shot @/right.raw; $bye" "$U/tools.html"
  check "Gecko: the developer tools open and close, and its console runs what is typed" "$(sed -n 1,4p "$WORK/log" | paste -sd'|')" "tools loaded whole|tools is part|tools tools42|tools is whole"
  check "Gecko: \"Inspect\" shows that element" "$(sed -n 5,6p "$WORK/log" | paste -sd'|')" "tools is part|tools me"
  check "Gecko: they stay for the next page and a reload, and go with their tab" "$(sed -n '7,$p' "$WORK/log" | paste -sd'|')" "tools loaded part|tools loaded part|tools loaded whole|tools is part|tools is whole|tools is part|tools is whole"
  check "Gecko: their menu shows, and closes" "$(python3 "$K/screen.py" text "$WORK/menu.raw" 2340 680 200 90 | grep -o 'Dock to Right') $(python3 "$K/screen.py" text "$WORK/closed.raw" 2340 680 200 90 | grep -c Dock)" "Dock to Right 0"
  check "Gecko: docked beside the page" "$(python3 "$K/screen.py" text "$WORK/right.raw" 1060 90 800 40 | grep -o Inspector)" "Inspector"
  check "Gecko: nothing went wrong in them" "$(grep -c 'gecko: ' "$WORK"/*.app.log)" 0
}
# Whose files hold a visited address after quitting: our history, which the user can clear, and the cache; no history of the engines' own.
visits_in() {   # CONFIG DATA NAME
  go $2 $1 "wait 4000; ctrl 20; wait 600; ctrl 17; wait 600; $bye" "$U/ok.js?visit4242"
  check "$3: the only history is the browser's own" "$(grep -rla visit4242 "$WORK/data-$2/browser" | grep -vi '/cache' | sed 's|.*/browser/||' | sort | paste -sd' ')" "places.json"
}
visits() { visits_in a v Chromium; visits_in gecko vg Gecko; }
gk_print() {
  words() { pdftotext "$1" - | tr -d '\f' | grep . | paste -sd'|'; }
  local -x BEFORE; portal agreed
  go a gecko "until 20 ^print loaded; wait 900; move 80 125; click; until 12 ^went on; wait 500; ctrl 25; exists 12 @/agreed/2.pdf; wait 300; $bye" $U/print.html
  check "Gecko: a page prints itself, and goes on afterwards" "$(sed -n 1,4p "$WORK/log" | paste -sd'|') $(words "$WORK/agreed/1.pdf")" "print loaded|beforeprint|afterprint|went on only on paper|as it was|the end"
  check "Gecko: Ctrl+P prints the page as it is now" "$(words "$WORK/agreed/2.pdf")" "only on paper|changed since|the end"
  check "Gecko: on the paper chosen in the desktop's dialog" "$(pdfinfo "$WORK/agreed/1.pdf" | grep -o '596 x 420 pts') $(sort -u "$WORK/agreed/printed")" "596 x 420 pts To print: 7"
  go a gecko "until 20 ^print loaded; wait 900; move 300 300; click; wait 300; ctrl 25; until 5 its own; wait 1500; $bye" "$U/print.html?own"; portal refused refuse
  go a gecko "until 20 ^print loaded; wait 900; move 80 125; click; until 8 ^went on; wait 500; $bye" $U/print.html
  check "Gecko: not printed if the page wants the key, or the user does not want to" "$(ls "$WORK/agreed" | grep -c pdf) $(ls "$WORK/refused" | grep -c pdf) $(has 'went on')" "2 0 yes"
}
# Links for other programs: asked about, opened, refused; none that opens it; in a new tab, which must not stay; a page that asks by
# itself, just after a click and long after. The desktop's own tools are stand-ins: no real program starts.
outside_in() {   # ENGINE NAME
  local d="$WORK/desk"; mkdir -p "$d/bin" "$d/share/applications"; printf '#!/bin/bash\necho "$*" >> "%s/opened"\n' "$d" > "$d/bin/xdg-open"
  printf '#!/bin/bash\n[ "$3" = x-scheme-handler/mailto ] && echo letters.desktop\ntrue\n' > "$d/bin/xdg-mime"; chmod +x "$d"/bin/*
  printf '[Desktop Entry]\nName=Letters\nExec=letters\n[Desktop Action new]\nName=Another\n' > "$d/share/applications/letters.desktop"
  local -x PATH="$d/bin:$PATH" XDG_DATA_DIRS="$d/share:/usr/local/share:/usr/share"
  go a $1 "until 20 ^outside loaded; wait 900; move 80 150; click; wait 1000; shot @/ask.raw; key 28; wait 400; move 80 220; click; wait 1000; shot @/none.raw; key 28; wait 400; move 90 360; click; wait 1200; key 1; wait 500; move 120 290; click; wait 2600; key 28; wait 400; move 100 430; click; wait 7300; shot @/late.raw; $bye" $U/outside.html
  local ask="1080 126 400 26"
  check "$2: a link for another program is asked about" "$(python3 "$K/screen.py" text "$WORK/ask.raw" $ask | grep -o 'wants to open Letters') $(python3 "$K/screen.py" text "$WORK/none.raw" $ask | grep -o 'No program')" "wants to open Letters No program"
  check "$2: opened if agreed to, not if refused" "$(paste -sd'|' "$d/opened")" "mailto:ada@example.org?subject=Hello%20there|mailto:late@example.org"
  check "$2: its page stays, and no empty tab" "$(paste -sd'|' "$WORK/log")" "outside loaded|click mail|click nobody's|click new tab|click later, by itself|click much later"
  check "$2: no question long after a click" "$(python3 "$K/screen.py" text "$WORK/late.raw" $ask | grep -c 'wants')" 0
}
outside() { outside_in plain Chromium; }; gk_outside() { outside_in gecko Gecko; }
# A site whose certificate nobody vouches for: the engine warns, the lock says so, too, and also after going on regardless.
gk_password() {
  password_in gecko a "Gecko: "
  check "Gecko: no password in what the helper says" "$(grep -ac hunter "$WORK/run.app.log")" 0
}
gk_certificate() {
  rm -f "$WORK/port-tls"; python3 "$K/tls.py" "$WORK" "$WORK/log" "$WORK/port-tls" & local tls=$! lock="move 196 66; click; wait 700"
  for _ in $(seq 200); do [ -s "$WORK/port-tls" ] && break; sleep .05; done
  go a gecko "until 20 ^tls turned away; wait 2500; $lock; shot @/t1.raw; move 1400 1300; click; wait 400; move 1602 876; click; wait 2000; move 1532 1198; click; until 10 ^tls page /; wait 1500; $lock; shot @/t2.raw; key 1; ctrl 38; wait 300; type ${U#http://}/links.html; key 28; served 10 /links.html; wait 1200; $lock; shot @/t3.raw; $bye" "https://sub.news.localhost:$(cat "$WORK/port-tls")/"
  kill $tls; for i in 1 2 3; do python3 "$K/screen.py" text "$WORK/t$i.raw" 40 88 330 60 | tr '\n' ' '; echo; done > "$WORK/lock"
  check "Gecko: a certificate that is not in order: warned, then let through" "$(times 'tls page /') $(grep -c "^Not safe: this site's certificate is not in order" "$WORK/lock")" "1 2"
  check "and what is said of it ends with the next page" "$(sed -n 3p "$WORK/lock" | grep -c 'Not safe')" 0
}
# What the browser does for extensions: gecko-extension/ goes through it, and tells.
gk_extension() {
  local profile="$WORK/data-x/browser/gecko/profile"; mkdir -p "$profile/extensions"
  (cd "$K/gecko-extension" && python3 -m zipfile -c "$profile/extensions/test@nivium.org.xpi" *)
  printf 'user_pref("xpinstall.signatures.required", false);\nuser_pref("extensions.autoDisableScopes", 0);\n' > "$profile/user.js"
  # From the second start on, it has its say before the first page asks for anything.
  go x gecko "served 20 /gext.html; until 20 ^ext ready; $bye" $U/gext.html
  go x gecko "until 30 ^ext ready; wait 300; alt 37; until 5 ^ext command; move 900 900; rclick; wait 600; move 980 1047; click; wait 500; move 940 916; click; until 5 ^ext menu one; move 44 124; rclick; wait 600; move 104 234; click; wait 500; move 100 172; click; until 5 ^ext menu two; move 2426 66; click; until 5 ^ext has a popup; wait 300; click; until 5 ^ext popup over; wait 900; shot @/x1.raw; move 2390 114; click; until 5 ^ext popup closes; wait 500; shot @/x2.raw; ctrlshift 49; wait 700; type $U/gext.html?private; key 28; served 10 private; wait 1200; $bye" $U/gext.html
  check "Gecko: extensions: requests, tabs, windows, pictures, storage, containers, sign-ins, downloads" "$(grep -a '^ext' "$WORK/log" | sed '/^ext ready/,$d; s/^ext //' | paste -sd'|')" "request refused|tabs: true true for extensions|made: behind true, renamed, 2 tabs, then 1|window: 1 more, popup, 1 tab, then 0|front: true|picture: true|kept: 1|container: true|sign-in: ?code=7|download: complete"
  check "Gecko: extensions: shortcut, menu, button, popup, not in private tabs" "$(grep -a '^ext' "$WORK/log" | sed '1,/^ext ready/d; s/^ext //' | paste -sd'|')" "command go|menu one, link none, checked undefined, tab true|menu two, link /links.html, checked true, tab true|clicked in /gext.html, active true|has a popup now|popup over /gext.html, 260 x 120|popup closes"
  # An extension whose page opened before the engine's channels were known never ended its start (1 of 3 starts on a Mac).
  check "Gecko: extensions: the start comes to its end" "$(grep -ac "No such JSWindowActor" "$WORK/run.app.log")" 0
  check "Gecko: extensions: the popup is seen, then gone" "$(python3 "$K/screen.py" colour "$WORK/x1.raw" 2500 180) $(python3 "$K/screen.py" colour "$WORK/x2.raw" 2500 180)" "224466 ffffff"
}
# A button let go outside the page area (words marked up into the toolbar): the page is told, and that the pointer left.
held_with() {   # ENGINE NAME DATA
  go "$3" "$1" "until 20 held loaded; wait 700; move 300 160; press; wait 100; move 320 162; wait 50; move 400 164; wait 100; move 400 50; wait 200; release; wait 300; move 420 50; wait 300; move 400 300; wait 50; move 404 302; wait 400; $bye" $U/held.html
  check "$2: a button let go over the toolbar" "$(count '^held up') $(grep '^held move' "$WORK/log" | tail -1)" "1 held move 0"
}
held() { held_with http Chromium a; held_with gecko Gecko a; }
held_lady() { local WORK="${XDG_RUNTIME_DIR:-/tmp}/nh-$BASHPID"; mkdir -p "$WORK"; configs; serve; held_with lady Ladybird q; unserve; rm -rf "${WORK:?}"; }   # a short path, as in `cookies_stay`
# A page that names no colours is black on white, also in a dark browser, which asks pages for dark colours.
plain_in() {   # ENGINE DATA
  config dark "theme = \"Dark\"\nhttps_only = false\ndefault_engine = \"$1\"\n"
  go "$2" dark "until 20 ^plain; wait $([ "$1" = Ladybird ] && echo 3000 || echo 700); shot @/plain-$1.raw; $bye" $U/plain.html   # its first picture may take a second
  check "$1: a plain page in the dark" "$(grep -a '^plain' "$WORK/log" | tail -1) on $(python3 "$K/screen.py" colour "$WORK/plain-$1.raw" 1200 900)" "plain rgb(0, 0, 0) asked dark on ffffff"
}
plain() { plain_in Chromium a; plain_in Gecko a; }
plain_lady() { local WORK="${XDG_RUNTIME_DIR:-/tmp}/np-$BASHPID"; mkdir -p "$WORK"; configs; serve; plain_in Ladybird q; unserve; rm -rf "${WORK:?}"; }   # a short path, as in `cookies_stay`
# Pages have the desktop's keyboard: its layout (Polish here), Num Lock and Caps Lock, also when those were on before or are pressed
# in the page. (The probe says what a desktop would: the key, then that the lock is on.)
keys_in() {   # ENGINE NAME DATA
  local pad= c; for c in 71 72 73 75 76 77 79 80 81 82 83 98 55 74 78; do pad+="key $c; wait 30; "; done
  LAYOUT=pl go "$3" "$1" "locks 16; until 20 keys loaded; wait 700; move 400 160; click; wait 200; $pad key 96; until 5 1x ^typed; key 69; locks 0; wait 100; key 71; wait 30; key 80; wait 30; key 28; until 5 2x ^typed; key 69; locks 16; wait 100; key 71; wait 30; key 80; wait 30; key 28; until 5 3x ^typed; altgr 30; wait 30; altgr 38; wait 30; locks 18; wait 50; type ab; wait 50; locks 16; wait 50; type ab; wait 50; key 28; until 5 4x ^typed; $bye" $U/keys.html
  check "$2: numpad, its lock, and the desktop's layout" "$(grep -a '^typed' "$WORK/log" | sed 's/ heard.*//; s/^typed //' | paste -sd'|')" "7894561230,/*-+||72|ąłABab"
  check "$2: the numpad moves without its lock" "$(grep -a '^typed' "$WORK/log" | sed -n '2s/.*heard //p')" "NumLock Home ArrowDown Enter"
}
keys_all() { keys_in http Chromium a; keys_in gecko Gecko a; }
keys_lady() { local WORK="${XDG_RUNTIME_DIR:-/tmp}/nn-$BASHPID"; mkdir -p "$WORK"; configs; serve; keys_in lady Ladybird q; unserve; rm -rf "${WORK:?}"; }   # a short path, as in `cookies_stay`
# Back to a page from memory or anew: the tab has that page's title again, forward again the other's.
back_in() {   # ENGINE DATA
  echo "swaymsg -t get_tree | grep -oE '\"name\": \"[^\"]* - Nivium\"' | cut -d'\"' -f4 >> '$WORK/log'" > "$WORK/title"
  config back "https_only = false\ndefault_engine = \"$1\"\n"
  go "$2" back "served 20 /links.html; wait 1500; move 100 135; click; served 8 /widgets.html; wait 1500; do @/title; move 23 64; click; wait 1500; do @/title; move 54 64; click; wait 1500; do @/title; move 1200 900; bclick; wait 1500; do @/title; fclick; wait 1500; do @/title; $bye" $U/links.html
  check "$1: back and forward, in the bar and with the mouse's own buttons" "$(grep -a ' - Nivium$' "$WORK/log" | paste -sd,)" "widgets - Nivium,links - Nivium,widgets - Nivium,links - Nivium,widgets - Nivium"
}
back() { back_in Chromium a; back_in Gecko a; }
back_lady() { local WORK="${XDG_RUNTIME_DIR:-/tmp}/nb-$BASHPID"; mkdir -p "$WORK"; configs; serve; back_in Ladybird q; unserve; rm -rf "${WORK:?}"; }   # a short path, as in `cookies_stay`
# A page fills its area at once: in the first tab, in new ones (the window is as large as it gets, so nothing tells the
# size a second time) and in a tab that changes its engine, with True glass, too.
size_in() {   # ENGINE DATA [SETTINGS]
  local other=Chromium; [ "$1" = Chromium ] && other=Gecko
  config size "https_only = false\ndefault_engine = \"$1\"\n${3:-}[site_engines]\n\"127.0.0.1\" = \"$other\"\n"
  local own=$U/size.html away=http://127.0.0.1:$PORT/size.html
  go "$2" size "until 20 ^size 1; ctrl 20; wait 400; type $own?2; key 28; until 20 ^size 2; wait 300; shot @/size-$1.raw; ctrl 38; wait 200; type $away?3; key 28; until 20 ^size 3; ctrl 38; wait 200; type $own?4; key 28; until 20 ^size 4; $bye" "$own?1"
  check "$1: pages fill their area${3:+, True glass}: first tab, new tab, other engine, back" "$(grep -aoE '^size [0-9] .*' "$WORK/log" | cut -d' ' -f3 | sort | uniq -c | awk '{print $1}')" 4
  check "$1: and new tabs start in it${3:+, True glass}" "$(grep -aoE '^(start [234]|size 1) .*' "$WORK/log" | cut -d' ' -f3 | sort | uniq -c | awk '{print $1}')" 4
}
# Typing the address of another site: its zoom applies at once, and the tab does not keep the last site's icon.
site_change() {   # [ENGINE]
  config change "https_only = false\ndefault_engine = \"${1:-Chromium}\"\n[site_zoom]\n\"sub.news.localhost\" = 1.5\n"
  local red=http://127.0.0.1:$PORT/icon.html?red own=$U/icon.html
  go a change "until 20 ^icon; wait 900; shot @/red.raw; ctrl 38; wait 300; type ${own#http://}; key 28; until 20 2x ^icon; wait 900; shot @/own.raw; ctrl 38; wait 300; type ${red#http://}; key 28; until 20 3x ^icon; wait 900; shot @/red2.raw; $bye" "$red"
  check "${1:-Chromium}: a site's own zoom, there only" "$(grep -aoE '^icon [a-z]+' "$WORK/log" | cut -d' ' -f2 | tr '\n' ' ')" "plain zoomed plain "
  check "${1:-Chromium}: the icon goes with its site" "$(for s in red own red2; do S colour "$WORK/$s.raw" 26 25; done | sed 's/^f[c-f]0[0-3]0[0-3]$/red/; /^red$/!s/.*/none/' | tr '\n' ' ')" "red none red "
}
gk_site_change() { site_change Gecko; }
size() { size_in Chromium a; }
gk_size() { size_in Gecko a; }; gk_size_glass() { size_in Gecko a "glass = true\n"; }
# A page that sits still, while the window gets another size behind one of our own pages: it still fills its area once it is
# back. (Gecko forgot that about one time in four, so several times.)
gk_still() {
  config g 'default_engine = "Gecko"\n'; window 1500 900; echo "swaymsg \"[pid=\$(cat '$WORK/pid')] floating disable\" > /dev/null" > "$WORK/large"; local i s=
  for i in 1 2 3 4 5 6; do s+="ctrl 20; wait 500; do @/window-1500-900; wait 500; ctrl 17; wait 600; ctrl 20; wait 500; do @/large; wait 700; ctrl 17; wait 900; shot @/s$i.raw; "; done
  go a g "until 15 Alpha loaded; wait 900; ${s}ctrl 16; wait 1500" "$U/side.html?n=Alpha"
  check "Gecko: a still page fills its area after the window grew behind another tab" "$(for i in 1 2 3 4 5 6; do python3 "$K/screen.py" colour "$WORK/s$i.raw" 2400 1300; done | sort | uniq -c | xargs)" "6 f4b6b6"
}
# The monitor's scale changes to 1.5 and back, as for a window that goes to another monitor and returns, and the window gets
# another size in between: the page has the right size and place each time, nothing of it lies outside the window, and a click
# lands where it points.
scaled_in() {   # ENGINE DATA MORE_CONFIG
  config sc "default_engine = \"$1\"\n$3"; local f name="$1${3:+, glass}"; for f in 1.5 1; do echo "swaymsg 'output * scale $f' > /dev/null" > "$WORK/scale-$f"; done; window 1200 700
  go "$2" sc "until 20 Alpha loaded; wait 1500; shot @/a.raw; do @/scale-1.5; wait 900; do @/window-1200-700; wait 1500; shot @/b.raw; move 1200 700; click; wait 300; type hello; wait 700; do @/scale-1; wait 1500; move 100 700; wait 700; shot @/d.raw; ctrl 16; wait 1200" "$U/side.html?n=Alpha"
  # Where the page's white field lies in each picture, its left edge and its width, against where it belongs.
  field() { python3 -c '
import re,sys
d=open(sys.argv[1],"rb").read(); best=(0,0); want=[float(v)*float(sys.argv[2]) for v in sys.argv[3:]]
for y in range(200,1000,20):
    row=d[y*2560*3:(y+1)*2560*3]; line="".join("w" if row[x*3:x*3+3]==b"\xff\xff\xff" else "." for x in range(len(row)//3))
    for m in re.finditer("w+",line):
        if m.end()-m.start()>best[1]: best=(m.start(),m.end()-m.start())
print("right" if max(abs(a-b) for a,b in zip(best,want))<=12 else f"at {best[0]}, {best[1]} wide")' "$WORK/$1.raw" $2 $((500 + inset)) 600; }
  local inset=0; [ -z "$3" ] || inset=8
  check "$name: the field in the page at scale 1, 1.5 and 1 again" "$(field a 1), $(field b 1.5), $(field d 1)" "right, right, right"
  check "$name: nothing of the page outside the window" "$(for p in "b 1850 300" "b 900 1100" "d 1300 300" "d 600 800"; do set -- $p; python3 "$K/screen.py" colour "$WORK/$1.raw" $2 $3; done | sort -u | xargs)" 000000
  check "$name: the page knows its size" "$(grep -aoE 'side Alpha width .*' "$WORK/log" | tail -1)" "side Alpha width $((1200 - 2 * inset))"
  check "$name: a click lands where it points at scale 1.5" "$(grep -aoE 'side Alpha typed .*' "$WORK/log" | tail -1)" "side Alpha typed hello"
}
# On a scaled monitor: a dropdown opens under its field and takes a click where its entry is seen, and a window of an odd size
# still has a sharp page: it begins and ends between two pixels of the monitor.
odd_in() {   # ENGINE DATA ENTRY_X ENTRY_Y
  config od "default_engine = \"$1\"\n"; echo "swaymsg 'output * scale 1.5' > /dev/null" > "$WORK/scale-1.5"; for f in "1201 703" "1000 641" "1333 750"; do window $f; done
  go "$2" od "until 20 sharp loaded; do @/scale-1.5; wait 1500; move 240 227; click; wait 900; shot @/open.raw; move $3 $4; wait 200; click; until 5 sharp chose; do @/window-1201-703; wait 1500; shot @/a.raw; do @/window-1000-641; wait 1500; shot @/b.raw; do @/window-1333-750; wait 1500; shot @/c.raw; ctrl 16; wait 1200" "$U/sharp.html"
  check "$1: at scale 1.5 the second entry of a dropdown is where it is seen" "$(grep -ao 'sharp chose .*' "$WORK/log")" "sharp chose Two"
  check "$1: windows of odd sizes: single pixels at scale 1.5" "$(grey a), $(grey b), $(grey c)" "sharp, sharp, sharp"
}
# Whether a part from the middle of the chessboard, at scale 1.5, is pure black and white.
grey() { python3 -c '
import sys
W=2560; d=open(sys.argv[1],"rb").read(); n=[0,0,0]
for y in range(600,640):
    for x in range(900,960):
        p=d[(y*W+x)*3:(y*W+x)*3+3]; n[0 if max(p)<9 else 1 if min(p)>246 else 2]+=1
print("sharp" if n[2]==0 and abs(n[0]-n[1])<60 else f"black {n[0]} white {n[1]} other {n[2]}")' "$WORK/$1.raw"; }
# Gecko does not say how large the picture of a dragged link is meant to be: as large as the link itself.
gk_drag_size() {
  config ds 'default_engine = "Gecko"\n'; echo "swaymsg 'output * scale 1.5' > /dev/null" > "$WORK/scale-1.5"
  go a ds "until 20 sharp loaded; do @/scale-1.5; wait 1500; move 80 335; wait 300; press; wait 200; move 110 345; wait 100; move 130 360; wait 200; move 900 900; wait 200; move 1200 1000; wait 700; shot @/drag.raw; release; wait 500; ctrl 16; wait 1200" "$U/sharp.html"
  # How wide what is not the page's own green is, in these columns and rows.
  wide() { python3 -c '
import sys
d=open(sys.argv[1],"rb").read(); l,r,t,b=map(int,sys.argv[2:]); g=bytes.fromhex("b6e6b6")
x=[x for y in range(t,b) for x in range(l,r) if d[(y*2560+x)*3:(y*2560+x)*3+3]!=g]; print(max(x)-min(x)+1 if x else 0)' "$WORK/drag.raw" $*; }
  local link=$(wide 0 300 310 375) picture=$(wide 900 1500 960 1050)
  check "Gecko: the picture of a dragged link is as large as the link, at scale 1.5" "$(( link > 50 && picture - link < 8 && link - picture < 8 ))" 1; echo "      link $link, picture $picture" >> "$WORK/sizes"
}
gk_odd() { odd_in Gecko a 140 326; }; odd() { odd_in Chromium a 120 326; }
# Pages are drawn in the pixels of the monitor: a chessboard of single pixels stays one, at scale 1.5, 1.25, 2 and 1.
sharp_in() {   # ENGINE DATA MORE_CONFIG
  config sh "default_engine = \"$1\"\n$3"; local f name="$1${3:+, glass}"; for f in 1.5 1.25 2 1; do echo "swaymsg 'output * scale $f' > /dev/null" > "$WORK/scale-$f"; done
  go "$2" sh "until 20 sharp loaded; wait 1200; do @/scale-1.5; wait 1800; shot @/a.raw; do @/scale-1.25; wait 1800; shot @/b.raw; do @/scale-2; wait 1800; shot @/c.raw; do @/scale-1; wait 1800; shot @/d.raw; ctrl 16; wait 1200" "$U/sharp.html"
  # The chessboard is where the first black pixel is; of a part in its middle, how much is pure black or white, and black as often as white.
  board() { python3 -c '
import sys
W=2560; d=open(sys.argv[1],"rb").read(); s=float(sys.argv[2])
x0,y0=int(600*s),int((92+300)*s)
n=[0,0,0]
for y in range(y0,y0+60):
    for x in range(x0,x0+60):
        p=d[(y*W+x)*3:(y*W+x)*3+3]; n[0 if max(p)<9 else 1 if min(p)>246 else 2]+=1
print("sharp" if n[2]==0 and abs(n[0]-n[1])<60 else f"black {n[0]} white {n[1]} other {n[2]}")' "$WORK/$1.raw" $2; }
  check "$name: single pixels at scale 1.5, 1.25, 2 and 1" "$(board a 1.5), $(board b 1.25), $(board c 2), $(board d 1)" "sharp, sharp, sharp, sharp"
  check "$name: the page knows the scale" "$(grep -aoE 'sharp ratio [0-9.]+' "$WORK/log" | awk '{print $3}' | uniq | xargs)" "1 1.5 1.25 2 1"
}
gk_sharp() { sharp_in Gecko a; }; gk_sharp_glass() { sharp_in Gecko a "glass = true\n"; }; sharp() { sharp_in Chromium a; }
sharp_lady() { local WORK="${XDG_RUNTIME_DIR:-/tmp}/nc-$BASHPID"; mkdir -p "$WORK"; configs; serve; sharp_in Ladybird q; unserve; rm -rf "${WORK:?}"; }
gk_scaled() { scaled_in Gecko a; }; gk_scaled_glass() { scaled_in Gecko a "glass = true\n"; }; scaled() { scaled_in Chromium a; }
scaled_lady() { local WORK="${XDG_RUNTIME_DIR:-/tmp}/nc-$BASHPID"; mkdir -p "$WORK"; configs; serve; scaled_in Ladybird q; unserve; rm -rf "${WORK:?}"; }   # a short path, as in `cookies_stay`
size_lady() { local WORK="${XDG_RUNTIME_DIR:-/tmp}/ns-$BASHPID"; mkdir -p "$WORK"; configs; serve; size_in Ladybird q; unserve; rm -rf "${WORK:?}"; }   # a short path, as in `cookies_stay`
# Everyday use of several tabs: what is typed, clicked and scrolled reaches the tab on screen, after switching, closing,
# reopening and loading anew.
use_in() {   # ENGINE DATA
  config use "https_only = false\ndefault_engine = \"$1\"\n"; local u=$U/use.html
  go "$2" use "until 20 ^use 1 there; wait 500; type one; until 5 ^use 1 typed one; ctrl 20; wait 400; type $u?2; key 28; until 15 ^use 2 there; wait 500; type two; until 5 ^use 2 typed two; ctrl 20; wait 400; type $u?3; key 28; until 15 ^use 3 there; wait 500; type three; until 5 ^use 3 typed three; ctrl 15; wait 500; type x; until 5 ^use 1 typed onex; ctrlshift 15; wait 500; type y; until 5 ^use 3 typed threey; move 1200 900; scroll 20; until 5 ^use 3 scrolled true; shot @/use-$1.raw; ctrl 17; wait 700; type z; until 5 ^use [12] typed (onex|two)z; ctrlshift 20; until 15 2x ^use 3 there; wait 700; type again; until 5 ^use 3 typed again; ctrl 19; until 15 3x ^use 3 there; wait 700; move 120 137; click; type last; until 5 ^use 3 typed .*last; $bye" "$u?1"
  check "$1: typing, scrolling, switching, closing, reopening and reloading with several tabs" "$(grep -aE '^use (1 typed one|2 typed two|3 typed three|1 typed onex|3 typed threey|3 scrolled true|[12] typed (onex|two)z|3 typed again|3 typed .*last)$' "$WORK/log" | sort -u | wc -l)" 9
}
gk_use() { use_in Gecko a; }; use() { use_in Chromium a; }
use_lady() { local kept=$WORK WORK="${XDG_RUNTIME_DIR:-/tmp}/nu-$BASHPID"; mkdir -p "$WORK"; configs; serve; use_in Ladybird q; unserve; grep -aq "^use 3 typed .*last" "$WORK/log" || cp -r "$WORK" "$kept/left-behind"; rm -rf "${WORK:?}"; }   # a short path, as in `cookies_stay`
# Many tabs opened, switched and closed in haste while the window changes its size: the page on screen still fills its area,
# takes typing, and nothing has crashed or been left behind.
storm_in() {   # ENGINE DATA
  config storm "https_only = false\ndefault_engine = \"$1\"\n"; local u=$U/use.html s="until 20 ^use 1 there" i
  window 1500 900; echo "swaymsg \"[pid=\$(cat '$WORK/pid')] floating disable\" > /dev/null" > "$WORK/large"
  for i in 2 3 4 5 6 7 8; do s="$s; ctrl 20; wait 150; type $u?$i; key 28; wait 200"; done
  s="$s; until 20 ^use 8 there"; for i in 1 2 3 4 5 6; do s="$s; ctrl 15; wait 60; ctrl 15; do @/window-1500-900; wait 60; ctrlshift 15; do @/large; ctrl 15; wait 40"; done
  s="$s; ctrl 17; wait 40; ctrl 17; wait 40; ctrl 17; wait 40; ctrl 2; wait 1500; type still; until 8 ^use 1 typed still; wait 500; shot @/storm-$1.raw"
  go "$2" storm "$s; $bye" "$u?1"
  check "$1: many tabs in haste: typing arrives, the page fills the window" "$(has 'use 1 typed still') $(python3 "$K/screen.py" colour "$WORK/storm-$1.raw" 2400 1300 | grep -cv ffffff) $(wc -l < "$WORK/left") left" "yes 1 0 left"
}
gk_storm() { storm_in Gecko a; }
# What a page can tell this computer by: other pictures on another site, only common fonts; with the switch off, the truth.
# finger CONFIG ENGINE [DATA]: what tells computers apart differs by site, and nothing breaks.
finger() {
  local e=$2 d=${3:-a} k boxes run="until 25 ^fp done; ctrl 38; wait 300; type http://shop.localhost:$PORT/fp.html; key 28; until 25 2x ^fp done; $bye"
  told() { for k in canvas dataurl webgl sound; do echo "$k $(grep -a "^fp $k=" "$WORK/log" | sort -u | wc -l)"; done | paste -sd' '; }
  own() { grep -a '^fp fonts=' "$WORK/log" | head -1 | cut -d= -f2 | tr , '\n' | grep -vcxE 'Arial|DejaVu Sans|Noto Sans|Noto Sans Mono|Liberation Sans'; }
  go $d $1 "$run" $U/fp.html; check "$e: another fingerprint on another site" "$(told)" "canvas 2 dataurl 2 webgl 2 sound 2"
  check "$e: no fonts but common ones, and pictures stay usable" "$(own) $(count '^fp (canvas again=same|opaque stays=yes|single pixel=(exact|[1-6] WRONG))')" "0 6"
  go $d $1 "until 20 ^scripts; $bye" $U/scripts.html; k=$(grep -a '^scripts' "$WORK/log"); boxes=${k:-none}
  go $d $1 "until 20 ^workers; $bye" $U/workers.html; check "$e: workers tell the page's number of threads" "$(grep -aoE '^workers .*, in' "$WORK/log")" "workers 40 of 40 agree, within true, shared true, in"
  go $d $1 "until 20 ^frames; $bye" $U/frames.html; check "$e: frames of every kind have the page's values" "$(grep -a '^frames ' "$WORK/log")" "frames blank same, srcdoc same, sandbox same, data same, blob same"
  config bare "https_only = false\ndefault_engine = \"$e\"\nresist_fingerprinting = false\n"
  go $d bare "until 20 ^scripts; $bye" $U/scripts.html; check "$e: the protection turns no script's text into boxes" "$boxes" "$(grep -a '^scripts' "$WORK/log")"
  go $d bare "$run" $U/fp.html; check "$e: without the protection, the truth" "$(told) $([ "$(own)" -gt 0 ] && echo fonts)" "canvas 1 dataurl 1 webgl 1 sound 1 fonts"
}
# The same in Chromium (Linux): Gecko fetches the module, and the browser starts once more to use it, with its tabs. Then
# without that; in the other way a page can ask; and how the functions that stand before the engine's look to a page.
ALLOW="move 2369 65; click; wait 1300; move 309 274; click"   # the button in the address bar, and the question's
cr_protected() {
  local w="$WORK/data-a/browser/chromium/WidevineCdm" other="http://other.localhost:$PORT/protected.html?info"
  # What the browser that starts again needs must not go with the first one.
  rm -f "$WORK/ended"; export AWAIT=$WORK/ended AWAIT_S=60; { for _ in $(seq 55); do sleep 1; grep -q ^plays "$WORK/log" && break; done; sleep 4; touch "$WORK/ended"; } &
  go a plain "until 20 ^refused; wait 1200; move 2369 65; click; wait 1300; shot @/asks.raw; move 309 274; click; exists 40 @/data-a/browser/chromium/WidevineCdm/latest-component-updated-widevine-cdm; wait 1500; shot @/ready.raw; tap 90 212 130 36 Switch to Gecko +115; until 30 ^plays; wait 400; shot @/plays.raw; $bye" "$U/protected.html?load"; unset AWAIT AWAIT_S
  check "Chromium: protected media: told no at once, asked, plays after a restart" "$(sed 's/usable.*/usable/' "$WORK/log" | paste -sd'|')" "ready|refused NotSupportedError at once|ready|access|key usable|plays"
  check "Chromium: the questions" "$(S many "$WORK/asks.raw" 'has to restart once' 12 100 340 220) $(S many "$WORK/ready.raw" 'Widevine is ready' 12 100 340 220)" "1 1"
  check "Chromium: one Widevine on the disk" "$(find "$WORK/data-a" -name libwidevinecdm.so | wc -l) $(find "$WORK/data-a" -name libwidevinecdm.so -printf '%i\n' | sort -u | wc -l)" "2 1"
  # Once a day, as something plays, it looks for a newer one.
  touch -d '2 days ago' "$w/latest-component-updated-widevine-cdm"; echo "for _ in \$(seq 60); do [ -n \"\$(find '$w' -name 'latest*' -mmin -60)\" ] && break; sleep .5; done" > "$WORK/looked"
  go a plain "until 20 ^plays; do @/looked; ctrl 38; wait 300; type ${other#http://}; key 28; until 20 2x ^ready; wait 900; move 150 140; click; until 5 ^refused; wait 1300; shot @/other.raw; move 309 234; click; until 10 3x ^ready; wait 900; move 150 140; click; until 20 2x ^plays; wait 300; $bye" "$U/protected.html?load"
  check "Chromium: looks for a newer Widevine once a day" "$(find "$w" -name 'latest*' -mmin -60 | wc -l)" 1
  check "Chromium: plays at once from then on; another site has to ask, in the other way there is" "$(count ^plays) $(count ^refused)" "2 1"
  go a plain "served 20 /plain.html; wait 1200; ctrlshift 49; wait 1500; type ${U#http://}/protected.html?own; key 28; until 20 ^ready; wait 900; move 150 140; click; until 5 ^refused; wait 1300; move 309 234; click; until 10 2x ^ready; wait 900; move 150 140; click; until 20 ^plays; wait 300; $bye" $U/plain.html
  check "Chromium: private tabs ask again" "$(sed 's/usable.*/usable/' "$WORK/log" | grep -v ^plain | paste -sd'|')" "ready|refused NotSupportedError at once|ready|access|key usable|plays"
  go a plain "until 20 ^plain: true; wait 300; $bye" "$U/protected.html?look"
  check "Chromium: what a page can tell of the browser's functions" "$(grep -v ^ready "$WORK/log" | cut -c1-85 | LC_ALL=C sort | paste -sd'|')" "decodingInfo(1) length+name+prototype, constructor|empty: TypeError: Failed to execute 'requestMediaKeySystemAccess' on 'Navigator': The|none: TypeError: Failed to execute 'requestMediaKeySystemAccess' on 'Navigator': 2 ar|open: org.w3.clearkey|plain: true|requestMediaKeySystemAccess(2) length+name+prototype, constructor|wrong: TypeError: Failed to execute 'requestMediaKeySystemAccess' on 'Navigator': Ill"
  config never 'drm = "Never"\n'; go a never "until 20 ^refused; wait 1500; shot @/off.raw; $bye" "$U/protected.html?load"
  check "Chromium: switched off: no button, Widevine deleted" "$(python3 "$K/screen.py" near "$WORK/off.raw" 2424 60 button:DBDFEC none:ECEEF1) $(ls -d "$w" 2>/dev/null | wc -l)" "none 0"
}
# The other answers: blocked; no connection; to Gecko instead of a restart, which does not ask again.
cr_protected_no() {
  mkdir -p "$WORK/data-b/browser/gecko/profile"; printf 'user_pref("media.gmp-manager.url", "https://127.0.0.1:9/");\nuser_pref("media.gmp-manager.allowLocalSources", false);\n' > "$WORK/data-b/browser/gecko/profile/user.js"
  go b plain "until 20 ^refused; wait 1200; $ALLOW; wait 6000; shot @/failed.raw; $bye" "$U/protected.html?load"
  check "Chromium: no download, no restart" "$(S many "$WORK/failed.raw" 'could not be downloaded') $(ls -d "$WORK/data-b/browser/chromium/WidevineCdm" 2>/dev/null | wc -l)" "1 0"
  go a plain "until 20 ^refused; wait 1200; move 2369 65; click; wait 1300; move 240 274; click; wait 600; key 63; until 10 2x ^refused; wait 1200; shot @/blocked.raw; move 223 66; click; wait 700; shot @/lock.raw; tap 100 90 420 200 Ask again; wait 500; key 1; wait 300; key 63; until 10 3x ^refused; wait 1200; $ALLOW; exists 40 @/data-a/browser/chromium/WidevineCdm/latest-component-updated-widevine-cdm; wait 1500; tap 90 212 130 36 Switch to Gecko; until 30 ^plays; wait 300; shot @/gecko.raw; $bye" "$U/protected.html?load"
  check "Chromium: blocked: no button, said under the lock" "$(python3 "$K/screen.py" near "$WORK/blocked.raw" 2424 60 button:DBDFEC none:ECEEF1) $(S many "$WORK/lock.raw" 'Protected media' 70 130 120 34)" "none 1"
  check "Chromium: to Gecko instead of a restart: plays there without another question" "$(count ^plays) $(S many "$WORK/gecko.raw" Gecko 100 50 100 40)" "1 1"
}
ask_click() {   # the page's own button lies beneath the question
  go a plain "until 20 ^ready; wait 900; move 150 140; click; until 5 ^refused; wait 1300; move 100 180; click; wait 900; shot @/asked.raw; $bye" "$U/protected.html"
  check "a click on a question's background is not one on the page" "$(count ^refused) $(S many "$WORK/asked.raw" 'play protected' 12 100 340 220)" "1 1"
}
gk_finger() { finger gecko Gecko; }; lady_finger() { local WORK="${XDG_RUNTIME_DIR:-/tmp}/nf-$BASHPID"; mkdir -p "$WORK"; configs; serve; finger lady Ladybird q; unserve; rm -rf "${WORK:?}"; }   # a short path, as in `cookies_stay`
engines_sheet() { sheet 1100 gk_download/g1 gk_dialogs/g2 gk_dialogs/g3 gk_find/g4; mv "$WORK/sheet.png" "$WORK/engines.png"; echo "Look at $WORK/engines.png: finished download, question, open dropdown, found words marked."; }
new="$new keys_lady use_lady size_lady held_lady plain_lady back_lady gk_kept gk_private lady_kept lady_private lady_finger"
[ "${BASH_SOURCE[0]}" = "$0" ] || return 0
rm -rf "$WORK"/data-*
together ${ONLY:-$engines_jobs}; no_crashes() { check "no crashes" "$(coredumpctl list --since "@$KIT_START" --no-pager 2>/dev/null | grep -cE 'gecko|firefox|ladybird')" 0; }; no_crashes; [ -n "$ONLY" ] || engines_sheet; echo "$fails failed, after $SECONDS s."; exit "$fails"
