#!/bin/bash
# The update notice: a fake release from the kit's server (server.py /release), asked by a build made with
# `--features fake-updates` (B_FAKE), which asks where THE_BROWSER_RELEASES says; the normal build (B) must not know that
# variable. The first check comes a minute after the start, then once a day: between runs the time of the last check is
# taken out of updates.json, as if a day had passed.
# usage: [WORK=dir] B=normal-browser B_FAKE=fake-updates-browser [JOBS=n] update.sh. Exit code: how many failed.
. "$(dirname "$(realpath "${BASH_SOURCE[0]}")")/lib.sh"
S() { python3 "$K/screen.py" "$@"; }
MENU="move 2536 65; click; wait 700"; MENUBOX="1960 80 600 120"   # the menu's first entry
DOT="2538 46 22 18"   # the menu button's top right corner: the dot
GENERAL="1000 100 800 700"; ON='https_only = false\ncheck_updates = true\n'
UPDATES() { echo "$WORK/data-a/browser/updates.json"; }
# fake VERSION "commands": a run of the fake-updates build that asks the kit's server; it waits for the question first.
fake() { config up "$ON"; THE_BROWSER_RELEASES="$U/release?$1" B="$B_FAKE" go a up "until 15 cookie; served 80 /release; wait 2000; $2" "$U/cookie.html"; }
# a day passed: the next run asks again
day() { python3 -c "import json,sys; p=sys.argv[1]; d=json.load(open(p)); d['checked']=None; json.dump(d,open(p,'w'))" "$(UPDATES)"; }
dot() { [ "$(S drawn "$WORK/$1.raw" $DOT)" -gt 8 ] && echo dot || echo none; }
questions() { grep -c '^/release?' "$WORK/log.served"; }   # the question, not the release page (/release.html)
up_shown() {   # 9.9.9 is out: dot, menu, Settings; Not now; hidden after a restart; 9.9.10 shows again
  fake 9.9.9 "shot @/dot.raw; $MENU; shot @/menu.raw; tap $MENUBOX Update to 9.9.9; until 10 release page; wait 1000; shot @/tab.raw; ctrl 51; wait 1500; shot @/general.raw; tap $GENERAL Not now; wait 1000; shot @/after.raw; ctrl 16; gone 8"
  check "asked once" "$(questions)" 1
  check "a newer version: the dot on the menu button" "$(dot dot)" dot
  check "the menu's first entry" "$(S many "$WORK/menu.raw" 'Update to 9.9.9' $MENUBOX) $(S find "$WORK/menu.raw" 'Update to 9.9.9' $MENUBOX | cut -d' ' -f2)" "1 116"
  check "it opens the release page in a new tab" "$(times 'release page') $(S tabs "$WORK/tab.raw" | tr '|' '\n' | grep -c .)" "1 2"
  check "Settings > General: version, the switch, the news and its buttons" "$(for w in 'Version 0.1.0' 'Check for updates' 'The Browser 9.9.9 is out' "What's new" 'Not now'; do S many "$WORK/general.raw" "$w" $GENERAL; done | tr '\n' ' ')" "1 1 1 1 1 "
  check "Not now: the line and the dot go" "$(S many "$WORK/after.raw" '9.9.9 is out' $GENERAL) $(dot after)" "0 none"
  day; fake 9.9.9 "shot @/again.raw; ctrl 51; wait 1500; shot @/again-general.raw; ctrl 16; gone 8"
  check "after a restart, asked again: the version put off stays hidden" "$(questions) $(dot again) $(S many "$WORK/again-general.raw" '9.9.9 is out' $GENERAL)" "1 none 0"
  day; fake 9.9.10 "shot @/newer.raw; ctrl 51; wait 1500; shot @/newer-general.raw; ctrl 16; gone 8"
  check "a newer one than that shows again" "$(dot newer) $(S many "$WORK/newer-general.raw" 'The Browser 9.9.10 is out' $GENERAL)" "dot 1"
  # Known from before: at the next start it shows at once, before any question.
  config up "$ON"; THE_BROWSER_RELEASES="$U/release?9.9.10" B="$B_FAKE" go a up "until 15 cookie; wait 3000; shot @/known.raw; ctrl 16; gone 8" "$U/cookie.html"
  check "known from before: shown at the start, without asking" "$(dot known) $(questions)" "dot 0"
}
# nothing VERSION: an answer that must show nothing
nothing() { fake "$1" "shot @/$1.raw; ctrl 51; wait 1500; shot @/$1-general.raw; ctrl 16; gone 8"; echo "$(questions) $(dot "$1") $(S many "$WORK/$1-general.raw" "${2:-9.9.9} is out" $GENERAL)"; }
up_older() { check "an older release (0.0.1): nothing" "$(nothing 0.0.1 0.0.1)" "1 none 0"; check "a draft: nothing" "$(rm -rf "$WORK/data-a"; nothing draft)" "1 none 0"; }
up_bad() { check "a prerelease: nothing" "$(nothing pre)" "1 none 0"; check "not found (404): nothing" "$(rm -rf "$WORK/data-a"; nothing 404)" "1 none 0"; check "an answer that is not JSON: nothing" "$(rm -rf "$WORK/data-a"; nothing garbage)" "1 none 0"; }
up_off() {   # check_updates = false (the kit's default): not one request, even with the address set
  THE_BROWSER_RELEASES="$U/release?9.9.9" B="$B_FAKE" go a plain "until 15 cookie; wait 75000; shot @/off.raw; ctrl 16; gone 8" "$U/cookie.html"
  check "switched off: not asked at all, in 75 s" "$(questions) $(dot off)" "0 none"
}
up_normal() {   # the normal build has no address to be pointed elsewhere
  check "the normal build does not know THE_BROWSER_RELEASES" "$(strings "$B" | grep -c THE_BROWSER_RELEASES)" 0
  check "the fake-updates build does (else these checks prove nothing)" "$([ "$(strings "$B_FAKE" | grep -c THE_BROWSER_RELEASES)" -gt 0 ] && echo yes)" yes
}
new="$new up_normal"; long="up_shown up_bad up_older up_off $long"; update_jobs="up_normal up_shown up_older up_bad up_off"
update_sheet() { sheet 1100 up_shown/dot up_shown/menu up_shown/general up_shown/after; mv "$WORK/sheet.png" "$WORK/update.png"; echo "Look at $WORK/update.png: dot; menu; Settings; after Not now."; }
[ "${BASH_SOURCE[0]}" = "$0" ] || return 0
[ -x "${B_FAKE:-}" ] || { echo "B_FAKE: a build with --features fake-updates is needed"; exit 1; }
together $update_jobs; update_sheet; echo "$fails failed."; exit "$fails"
