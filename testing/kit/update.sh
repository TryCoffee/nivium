#!/bin/bash
# The update notice: a fake release from the kit's server (server.py /release), asked by a build made with
# `--features fake-updates` (B_FAKE), which asks where THE_BROWSER_RELEASES says; the normal build (B) must not know that
# variable. The first check comes a minute after the start, then once a day: between runs the time of the last check is
# taken out of updates.json, as if a day had passed. The AppImage's own update runs against files of the kit's server,
# signed with a key made here (THE_BROWSER_KEY); its "new version" is a script that says it was started.
# usage: [WORK=dir] B=normal-browser B_FAKE=fake-updates-browser [JOBS=n] update.sh. Exit code: how many failed.
. "$(dirname "$(realpath "${BASH_SOURCE[0]}")")/lib.sh"
S() { python3 "$K/screen.py" "$@"; }
MENU="move 2536 65; click; wait 700"; MENUBOX="1960 80 600 120"   # the menu's first entry
DOT="2538 46 22 18"   # the menu button's top right corner: the dot
GENERAL="1000 100 800 700"; ON='https_only = false\ncheck_updates = true\n'
UPDATES() { echo "$WORK/data-a/browser/updates.json"; }
# fake VERSION "commands": a run of the fake-updates build that asks the kit's server; it waits for the question first.
VERSION=$(sed -n 's/^version = "\(.*\)"/\1/p' "$P/ui/Cargo.toml" | head -1)
OFFERBOX="2140 95 410 260"   # the message, on the page's top right corner
fake() { config up "$ON"; THE_BROWSER_RELEASES="$U/release?$1" B="$B_FAKE" go a up "until 15 cookie; served 80 /release; wait 2000; $2" "$U/cookie.html"; }
# a day passed: the next run asks again
day() { python3 -c "import json,sys; p=sys.argv[1]; d=json.load(open(p)); d['checked']=None; json.dump(d,open(p,'w'))" "$(UPDATES)"; }
dot() { [ "$(S drawn "$WORK/$1.raw" $DOT)" -gt 8 ] && echo dot || echo none; }
questions() { grep -c '^/release?' "$WORK/log.served"; }   # the question, not the release page (/release.html)
up_shown() {   # 9.9.9 is out: the message, the dot, menu, Settings; Not now; hidden after a restart; 9.9.10 shows again
  fake 9.9.9 "shot @/dot.raw; $MENU; shot @/menu.raw; tap $MENUBOX Update to 9.9.9; wait 700; shot @/box.raw; tap $OFFERBOX What's new; until 10 release page; wait 1000; shot @/tab.raw; ctrl 51; wait 1500; shot @/general.raw; tap $GENERAL Not now; wait 1000; shot @/after.raw; ctrl 16; gone 8"
  check "the message comes by itself; with the menu it goes, and from there it comes back" "$(for f in dot menu box after; do S many "$WORK/$f.raw" '9.9.9 is out' $OFFERBOX; done | tr '\n' ' ')" "1 0 1 0 "
  check "asked once" "$(questions)" 1
  check "a newer version: the dot on the menu button" "$(dot dot)" dot
  check "the menu's first entry" "$(S many "$WORK/menu.raw" 'Update to 9.9.9' $MENUBOX) $(S find "$WORK/menu.raw" 'Update to 9.9.9' $MENUBOX | cut -d' ' -f2)" "1 116"
  check "it opens the release page in a new tab" "$(times 'release page') $(S tabs "$WORK/tab.raw" | tr '|' '\n' | grep -c .)" "1 2"
  check "Settings > General: version, the switch, the news and its buttons" "$(for w in "Version $VERSION" 'Check for updates' 'The Browser 9.9.9 is out' "What's new" 'Not now'; do S many "$WORK/general.raw" "$w" $GENERAL; done | tr '\n' ' ')" "1 1 1 1 1 "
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

# known VERSION: found the day before, so that the message is there at the start.
known() { mkdir -p "$(dirname "$(UPDATES)")"; printf '{"checked":%s,"latest":{"version":"%s","page":"%s/release.html","appimage":"%s/files/The_Browser-%s-x86_64.AppImage","size":308000000},"put_off":null}' "$(date +%s)" "$1" "$U" "$U" "$1" > "$(UPDATES)"; }
NEW=The_Browser-9.9.9-x86_64.AppImage
# release FILE: a release with this file, 40 MB, signed with a key of our own; and an old AppImage (its text: old),
# started through a link with a space in its name.
release() {
  rm -rf "${WORK:?}/release" "${WORK:?}/app"; mkdir -p "$WORK/release" "$WORK/app"; mkdir -p -m 700 "$WORK/gpg"
  [ -f "$WORK/key.asc" ] || { gpg --homedir "$WORK/gpg" --batch --quiet --passphrase '' --quick-gen-key kit rsa2048 sign 2> /dev/null; gpg --homedir "$WORK/gpg" --batch --armor --export kit > "$WORK/key.asc"; }
  { printf '#!/bin/sh\necho "new: APPIMAGE=$APPIMAGE APPDIR=$APPDIR" > "%s"; mv "%s" "%s"; exit 0\n' "$WORK/started" "$WORK/started" "$WORK/restarted"; head -c 40000000 /dev/zero; } > "$WORK/release/$1"
  (cd "$WORK/release" && sha256sum "$1" > SHA256SUMS && gpg --homedir "$WORK/gpg" --batch --quiet --digest-algo SHA512 --armor --detach-sign --output SHA256SUMS.asc SHA256SUMS); gpgconf --homedir "$WORK/gpg" --kill all
  printf old > "$WORK/app/file"; chmod 755 "$WORK/app/file"; ln -s file "$WORK/app/The Browser.AppImage"
  echo "for _ in \$(seq 100); do cmp -s '$WORK/release/$NEW' '$WORK/app/file' && exit; sleep .2; done; exit 1" > "$WORK/there"
}
# app "commands": a run as that AppImage. KEY, AS, MOUNT: another key, file or place it is mounted at.
app() { config up "$ON"; THE_BROWSER_KEY=${KEY:-$WORK/key.asc} THE_BROWSER_RELEASES="$U/release?404" APPIMAGE="${AS:-$WORK/app/The Browser.AppImage}" APPDIR=${MOUNT:-$(dirname "$(realpath "$B_FAKE")")} B="$B_FAKE" go a up "until 15 cookie; wait 1500; $1" "$U/cookie.html"; }
UPDATE="tap $OFFERBOX Not now +85"            # the button right of it (white on blue: OCR does not read it)
RESTART="move 2480 193; click"            # "Restart now", below one line of text
shows() { S many "$WORK/$1.raw" "$2" $OFFERBOX; }
old() { [ "$(cat "$WORK/app/file" | head -c 9)" = old ] && echo old || echo changed; }
files() { ls -A "$WORK/app" | wc -l; }   # 2: the file and the link
up_app() {   # the AppImage gets the new version, keeps its place, and starts it with the same tabs
  release "$NEW"; known 9.9.9; export AWAIT=$WORK/restarted
  app "shot @/offer.raw; $UPDATE; wait 1500; shot @/getting.raw; $MENU; shot @/getting-menu.raw; key 1; wait 500; do @/there; wait 1000; $MENU; shot @/ready-menu.raw; tap $MENUBOX Restart to use; wait 700; shot @/ready.raw; $RESTART; exists 15 @/restarted; gone 8"; unset AWAIT
  check "the message: what will happen, how big it is" "$(shows offer '9.9.9 is out') $(shows offer '308 MB')" "1 1"
  check "it says how far it is, in the menu too" "$(shows getting 'Downloading') $(S many "$WORK/getting-menu.raw" 'Getting 9.9.9' $MENUBOX)" "1 1"
  check "then it is there, and the menu says so" "$(shows ready '9.9.9 is ready') $(S many "$WORK/ready-menu.raw" 'Restart to use 9.9.9' $MENUBOX)" "1 1"
  check "the new one is in the old one's place and may be started; the link still leads to it; nothing is left over" "$(cmp "$WORK/release/$NEW" "$WORK/app/file" && stat -c %a "$WORK/app/file") $(readlink "$WORK/app/The Browser.AppImage") $(files)" "755 file 2"
  check "Restart now starts it, without the old one's variables" "$(cat "$WORK/restarted")" "new: APPIMAGE= APPDIR="
  config up "${ON}restore_tabs = false\n"; B="$B_FAKE" go a up "until 15 cookie; wait 1000; shot @/tabs.raw; ctrl 16; gone 8"
  check "its tabs are back, though the settings do not ask for that" "$(count 'cookie')" 1
  B="$B_FAKE" go a up "wait 4000; shot @/later.raw; ctrl 16; gone 8"; check "only that once" "$(count 'cookie')" 0
}
# refused NAME WORDS [WAIT]: one try that must end with these words and leave the old one as it is
refused() { rm -f "$(UPDATES)"; known 9.9.9; app "$UPDATE; wait ${3:-1500}; shot @/$1.raw; ctrl 16; gone 8"; echo "$(shows "$1" "$2") $(old) $(files)"; }
asked_big() { grep -c "^/files/$NEW" "$WORK/log.served"; }
up_signed() {   # what is not signed by us, or not what was signed
  release "$NEW"
  check "a list signed by someone else: refused before the big download" "$(KEY=$P/website/the-browser.asc refused other 'not signed') $(asked_big)" "1 old 2 0"
  printf x >> "$WORK/release/$NEW"
  check "another file than the signed one: thrown away" "$(refused changed 'not signed' 7000) $(asked_big)" "1 old 2 1"
  release The_Browser-0.0.1-x86_64.AppImage; cp "$WORK/release/The_Browser-0.0.1-x86_64.AppImage" "$WORK/release/$NEW"
  check "an old release under a new name: refused" "$(refused older 'not signed') $(asked_big)" "1 old 2 0"
}
up_cut() {   # the network, Cancel, a second try
  release "$NEW"; touch "$WORK/release/$NEW.cut"
  check "a download cut short" "$(refused cut 'did not finish' 5000) $(asked_big)" "1 old 2 1"
  rm "$WORK/release/$NEW.cut" "$WORK/release/SHA256SUMS.asc"
  check "no signature there" "$(refused unsigned 'did not finish') $(asked_big)" "1 old 2 0"
  release "$NEW"; rm -f "$(UPDATES)"; known 9.9.9; touch "$WORK/release/$NEW.slow"; echo "rm '$WORK/release/$NEW.slow'" > "$WORK/fast"
  app "$UPDATE; wait 1500; tap $OFFERBOX Cancel; wait 1500; shot @/cancelled.raw; do @/fast; $UPDATE; do @/there; wait 800; shot @/second.raw; ctrl 16; gone 8"
  check "Cancel: the offer is back, the download stopped" "$(shows cancelled '308 MB') $(grep -c "^stopped /files/$NEW" "$WORK/log.served")" "1 1"
  check "Update after that works, and nothing is left over" "$(shows second '9.9.9 is ready') $(cmp "$WORK/release/$NEW" "$WORK/app/file" && files)" "1 2"
}
FULL="key 87"   # F11
up_once() {   # the message comes once; not over a fullscreen page; other programs' AppImages are not ours
  release "$NEW"; known 9.9.9
  app "$FULL; wait 1500; shot @/full.raw; $FULL; wait 1500; shot @/back.raw; move 2523 128; click; wait 700; shot @/closed.raw; ctrl 16; gone 8"
  check "not over a fullscreen page, but after it" "$(shows full '9.9.9 is out') $(shows back '9.9.9 is out')" "0 1"
  check "closed with its X: the dot stays" "$(shows closed '9.9.9 is out') $(dot closed)" "0 dot"
  app "shot @/again.raw; ctrl 16; gone 8"; check "the next start has the dot, no message" "$(shows again '9.9.9 is out') $(dot again)" "0 dot"
  mkdir -p "$WORK/mount"; rm -f "$(UPDATES)"; known 9.9.9
  MOUNT=$WORK/mount app "shot @/foreign.raw; ctrl 16; gone 8"
  check "started by another program that is an AppImage: that one is not offered an update" "$(shows foreign 'Its source and what') $(shows foreign '308 MB')" "1 0"
}
# system NAME FILE TEXT WORDS: a run as the package of a system with this file; copies the command
system() {
  rm -rf "${WORK:?}/root"; mkdir -p "$WORK/root/$(dirname "$2")"; printf "$3" > "$WORK/root/$2"; rm -f "$(UPDATES)"; known 9.9.9; config up "$ON"
  echo "timeout 3 wl-paste --no-newline > '$WORK/copied-$1'" > "$WORK/paste"
  THE_BROWSER_SYSTEM="$WORK/root" THE_BROWSER_RELEASES="$U/release?404" B="$B_FAKE" go a up "until 15 cookie; wait 1500; tap $OFFERBOX Copy; wait 700; shot @/$1.raw; do @/paste; ctrl 16; gone 8" "$U/cookie.html"
  echo "$(shows "$1" "$4") $(shows "$1" Copied) $(cat "$WORK/copied-$1")"
}
up_arch() {
  check "Arch: the command, copied" "$(system arch etc/pacman.conf '[options]\n[the-browser]\n' "system's updates")" "1 1 sudo pacman -Syu"
  check "Fedora" "$(system fedora etc/yum.repos.d/the-browser.repo '' "system's updates")" "1 1 sudo dnf upgrade --refresh the-browser"
}
up_debian() {
  check "Debian" "$(system debian etc/apt/sources.list.d/the-browser.sources '' "system's updates")" "1 1 sudo apt update && sudo apt install the-browser"
  check "a package got by hand: our installer" "$(system loose etc/pacman.conf '[options]\n' 'Later versions')" "1 1 curl -fsSL https://trycoffee.github.io/the-browser/install.sh | sh"
}
new="$new up_normal"; long="up_shown up_bad up_older up_off up_app up_cut up_signed $long"; update_jobs="up_normal up_shown up_older up_bad up_off up_app up_signed up_cut up_once up_arch up_debian"
update_sheet() { sheet 1100 up_shown/dot up_shown/menu up_shown/general up_shown/after up_app/offer up_app/getting up_app/ready up_signed/other up_arch/arch up_debian/loose; mv "$WORK/sheet.png" "$WORK/update.png"; echo "Look at $WORK/update.png: the message; menu; Settings; after Not now; the AppImage: offer, on its way, there, refused; Arch; a package got by hand."; }
[ "${BASH_SOURCE[0]}" = "$0" ] || return 0
[ -x "${B_FAKE:-}" ] || { echo "B_FAKE: a build with --features fake-updates is needed"; exit 1; }
together $update_jobs; update_sheet; echo "$fails failed."; exit "$fails"
