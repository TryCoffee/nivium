#!/bin/bash
# Gecko and Ladybird, the engines that run as helpers (Servo: regress.sh): what each can do, in normal and private tabs.
# usage: [WORK=dir] [B=browser] [JOBS=n] engines.sh. Exit code: how many failed.
. "$(dirname "$(realpath "${BASH_SOURCE[0]}")")/lib.sh"
engines_jobs="gk_trackers gk_boxes gk_foreign gk_rules gk_kept gk_private gk_fullscreen gk_download gk_dialogs gk_find held held_lady plain plain_lady back back_lady lady_kept lady_private"
# Every run ends by quitting: killed with the browser, Gecko aborts, which counts as a crash.
bye="ctrl 16; gone 8"
gk_trackers() { go a gecko "until 20 11x =(blocked|LOADED)$; wait 300; $bye" $U/trackers.html; check "Gecko: trackers blocked, also in workers and frames" "$(count '=blocked')" 9; check "Gecko: other scripts load" "$(has 'jquery)=LOADED') $(has 'own script=LOADED')" "yes yes"; }
gk_boxes() { go a gecko "until 20 5x ^(at load|added later|class changed later|normal text|in a frame)=; wait 300; $bye" $U/hide.html; check "Gecko: ad boxes hidden" "$(count '=hidden') $(has 'normal text=SHOWN')" "4 yes"; }
gk_foreign() { go a gecko "until 20 7x ^(own|third-party|server got) ; wait 300; $bye" $U/third.html; check "Gecko: foreign cookies and storage blocked" "$(has 'after=none') $(has 'third-party storage=blocked') $(has 'got -frame=none') $(has 'own=1')" "yes yes yes yes"; }
gk_rules() {
  local s=sub.news.localhost; config rules "default_engine = \"Gecko\"\nhttps_only = false\nown_rules = [\"$s##.card:has-text(Sponsored)\", \"$s##.mark:upward(2)\", '$s##.card:matches-attr(\"data-kind\"=\"/^promo-/\")', \"$s##.gone:remove()\", \"$s##.loud:style(color: red)\", \"$s##.plain\"]\n"
  go a rules "wait 1500; $bye" $U/ok.js; go a rules "until 20 9x ^rule ; wait 300; $bye" $U/rules.html; check "Gecko: the user's own rules" "$(count 'text=hidden|other=shown|upward=hidden|attribute=hidden|remove=removed|css=hidden|changed=hidden|back=shown|style=rgb.255, 0, 0')" 9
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
# A button let go outside the page area (words marked up into the toolbar): the page is told, and that the pointer left.
held_with() {   # ENGINE NAME DATA
  go "$3" "$1" "until 20 held loaded; wait 700; move 300 160; press; wait 100; move 320 162; wait 50; move 400 164; wait 100; move 400 50; wait 200; release; wait 300; move 420 50; wait 300; move 400 300; wait 50; move 404 302; wait 400; $bye" $U/held.html
  check "$2: a button let go over the toolbar" "$(count '^held up') $(grep '^held move' "$WORK/log" | tail -1)" "1 held move 0"
}
held() { held_with http Chromium a; held_with gecko Gecko a; held_with servo Servo a; }
held_lady() { local WORK="${XDG_RUNTIME_DIR:-/tmp}/nh-$BASHPID"; mkdir -p "$WORK"; configs; serve; held_with lady Ladybird q; unserve; rm -rf "${WORK:?}"; }   # a short path, as in `cookies_stay`
# A page that names no colours is black on white, also in a dark browser, which asks pages for dark colours.
plain_in() {   # ENGINE DATA
  config dark "theme = \"Dark\"\nhttps_only = false\ndefault_engine = \"$1\"\n"
  go "$2" dark "until 20 ^plain; wait 700; shot @/plain-$1.raw; $bye" $U/plain.html
  check "$1: a plain page in the dark" "$(grep -a '^plain' "$WORK/log" | tail -1) on $(python3 "$K/screen.py" colour "$WORK/plain-$1.raw" 1200 900)" "plain rgb(0, 0, 0) asked dark on ffffff"
}
plain() { plain_in Chromium a; plain_in Gecko a; plain_in Servo a; }
plain_lady() { local WORK="${XDG_RUNTIME_DIR:-/tmp}/np-$BASHPID"; mkdir -p "$WORK"; configs; serve; plain_in Ladybird q; unserve; rm -rf "${WORK:?}"; }   # a short path, as in `cookies_stay`
# Back to a page from memory or anew: the tab has that page's title again, forward again the other's.
back_in() {   # ENGINE DATA
  echo "swaymsg -t get_tree | grep -oE '\"name\": \"[^\"]* - Nivium\"' | cut -d'\"' -f4 >> '$WORK/log'" > "$WORK/title"
  config back "https_only = false\ndefault_engine = \"$1\"\n"
  go "$2" back "served 20 /links.html; wait 1500; move 100 135; click; served 8 /widgets.html; wait 1500; do @/title; move 23 64; click; wait 1500; do @/title; move 54 64; click; wait 1500; do @/title; $bye" $U/links.html
  check "$1: back and forward" "$(grep -a ' - Nivium$' "$WORK/log" | paste -sd,)" "widgets - Nivium,links - Nivium,widgets - Nivium"
}
back() { back_in Chromium a; back_in Gecko a; back_in Servo a; }
back_lady() { local WORK="${XDG_RUNTIME_DIR:-/tmp}/nb-$BASHPID"; mkdir -p "$WORK"; configs; serve; back_in Ladybird q; unserve; rm -rf "${WORK:?}"; }   # a short path, as in `cookies_stay`
engines_sheet() { sheet 1100 gk_download/g1 gk_dialogs/g2 gk_dialogs/g3 gk_find/g4; mv "$WORK/sheet.png" "$WORK/engines.png"; echo "Look at $WORK/engines.png: finished download, question, open dropdown, found words marked."; }
new="$new held_lady plain_lady back_lady gk_kept gk_private lady_kept lady_private"
[ "${BASH_SOURCE[0]}" = "$0" ] || return 0
rm -rf "$WORK"/data-*
together ${ONLY:-$engines_jobs}; no_crashes() { check "no crashes" "$(coredumpctl list --since "@$KIT_START" --no-pager 2>/dev/null | grep -cE 'gecko|firefox|ladybird')" 0; }; no_crashes; [ -n "$ONLY" ] || engines_sheet; echo "$fails failed, after $SECONDS s."; exit "$fails"
