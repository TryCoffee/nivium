#!/bin/bash
# An engine that stops answering: the browser says so and offers to restart it. Its main process is stopped by a signal here,
# which looks the same from outside. usage: [WORK=dir] [B=browser] [JOBS=n] stuck.sh. Exit code: how many failed.
. "$(dirname "$(realpath "${BASH_SOURCE[0]}")")/lib.sh"
bye="ctrl 16; gone 8"
# Asked every 4 s, three times 4 s to answer.
noticed="wait 17500"
stuck_config() { config stuck "https_only = false\ndefault_engine = \"$1\"\n[site_engines]\n\"127.0.0.1\" = \"$([ "$1" = Gecko ] && echo Chromium || echo Gecko)\"\n"; WHO="$1: "; }
# signal ENGINE NAME: a command that sends this signal to the engine's main process, and notes which that is.
signal() {
  local its; case $1 in Gecko) its='firefox-bin -app';; Ladybird) its='/browser-ladybird';; *) its='/browser-chromium';; esac
  cat > "$WORK/send-$2" <<SH
for e in /proc/[0-9]*/environ; do p=\${e//[!0-9]/}
  tr '\0' '\n' 2>/dev/null < \$e | grep -qxF "XDG_DATA_HOME=$WORK/data-a" || continue
  c=\$(tr '\0' ' ' < /proc/\$p/cmdline); case "\$c" in *' --type='*|*-contentproc*) ;; *'$its'*) kill -$2 \$p && echo \$p >> "$WORK/sent-$2";; esac
done; [ -s "$WORK/sent-$2" ]
SH
  echo "do @/send-$2"
}
stuck_tab() { echo "ctrl 20; wait 400; type $1; key 28"; }
page() { echo "${U#http://}/use.html?$1"; }
# stuck_said SHOT: whether it says so there. ended: a command that looks whether the first process stopped is gone; then $WORK/ended says so.
stuck_said() { python3 "$K/screen.py" many "$WORK/$1.raw" 'is not responding' 600 80 1400 90; }
ended() { echo "kill -0 \$(head -1 '$WORK/sent-STOP') 2>/dev/null && echo no > '$WORK/ended' || echo yes > '$WORK/ended'" > "$WORK/look-ended"; echo "do @/look-ended"; }
stuck_back() {   # ENGINE: it answers again after all; the user waits
  stuck_config "$1"; local stop go; stop=$(signal "$1" STOP) go=$(signal "$1" CONT)
  go a stuck "until 20 ^use 1 there; wait 800; type ab; until 5 ^use 1 typed ab; $stop; wait 9000; shot @/early.raw; wait 8500; shot @/stuck.raw; $go; wait 900; shot @/again.raw; type c; until 5 ^use 1 typed abc; $stop; $noticed; shot @/stuck2.raw; tap 600 80 1400 90 is not responding +307; wait 9000; shot @/waits.raw; $go; until 5 ^use 1 there; wait 5000; shot @/fine.raw; type d; until 5 ^use 1 typed abcd; $bye" "$U/use.html?1"
  check "said after some time, not at once" "$(stuck_said early)$(stuck_said stuck)$(stuck_said stuck2)" 011
  check "gone when it answers again, or the user wants to wait" "$(stuck_said again)$(stuck_said waits)$(stuck_said fine)" 000
  check "the page is as it was, in the same process" "$(count '^use 1 there') $(sort -u "$WORK/sent-STOP" | wc -l)" "1 1"
}
stuck_restart() {   # ENGINE: two tabs of it, one of another engine. (Neither button is read well: they are found from the words.)
  stuck_config "$1"; local stop; stop=$(signal "$1" STOP)
  go a stuck "until 20 ^use 1 there; $(stuck_tab "$(page 2)"); until 15 ^use 2 there; $(stuck_tab "127.0.0.1:$PORT/use.html?3"); until 20 ^use 3 there; wait 500; ctrlshift 15; wait 800; type hello; until 5 ^use 2 typed hello; ctrl 38; wait 300; type ${U#http://}/dl/slow; key 28; wait 2500; $stop; $noticed; shot @/stuck.raw; $(mark a); tap 600 80 1400 90 is not responding +400; until 20 2x ^use 2 there; $(ended); wait 700; shot @/back.raw; type more; until 5 ^use 2 typed more; ctrl 36; wait 900; shot @/downloads.raw; key 1; wait 1500; $(mark b); ctrlshift 15; until 20 2x ^use 1 there; wait 500; shot @/other.raw; $(mark c); $bye" "$U/use.html?1"
  check "said, and gone after the restart" "$(stuck_said stuck)$(stuck_said back)$(stuck_said other)" 100
  check "the tab on screen loads again, its neighbour when it is looked at" "$(between a b | grep -a ' there ' | cut -d' ' -f1-3 | paste -sd,)/$(between b c | grep -a ' there ' | cut -d' ' -f1-3 | paste -sd,)" "use 2 there/use 1 there"
  check "the other engine's page stays, the stopped one is gone" "$(count '^use 3 there') $(cat "$WORK/ended")" "1 yes"
  check "its download has failed, and says so" "$(python3 "$K/screen.py" text "$WORK/downloads.raw" 1700 90 860 200 | grep -c 'Failed: ')" 1
}
stuck_left() {   # ENGINE: the user closes its only tab instead, and later the browser
  stuck_config "$1"; local stop; stop=$(signal "$1" STOP)
  go a stuck "until 20 ^use 1 there; $(stuck_tab "127.0.0.1:$PORT/use.html?3"); until 20 ^use 3 there; ctrl 15; wait 800; $stop; $noticed; shot @/stuck.raw; ctrl 17; wait 900; $(ended); shot @/closed.raw; $(stuck_tab "$(page 2)"); until 15 ^use 2 there; wait 700; type x; until 5 ^use 2 typed x; shot @/new.raw; $stop; $noticed; shot @/stuck2.raw; ctrl 16; gone 4" "$U/use.html?1"
  check "its tab closes, the next one has a new engine" "$(stuck_said stuck)$(stuck_said closed)$(stuck_said new) $(cat "$WORK/ended") $(count '^use 2 there')" "100 yes 1"
  check "the browser closes at once" "$(stuck_said stuck2) $(wc -l < "$WORK/left")" "1 0"
}
stuck_busy() {   # ENGINE: only the page is busy, forever: its engine is not blamed, and the tab closes
  stuck_config "$1"
  go a stuck "served 20 /stuck.html; wait 1500; move 300 160; click; type a; until 5 ^stuck now; $noticed; wait 3000; shot @/busy.raw; ctrl 17; wait 900; $(stuck_tab "$(page 2)"); until 20 ^use 2 there; wait 700; type x; until 5 ^use 2 typed x; wait 300; shot @/after.raw; $bye" "$U/stuck.html"
  check "a busy page is not a stuck engine" "$(stuck_said busy)$(stuck_said after)" 00
}
stuck_jobs=
for e in back restart left busy; do for f in gk:Gecko cr:Chromium; do eval "${f%:*}_stuck_$e() { stuck_$e ${f#*:}; }"; stuck_jobs+=" ${f%:*}_stuck_$e"; done; done
# Ladybird needs a short path, as in `cookies_stay`.
stuck_lady() {   # JOB
  local kept=$WORK WORK="${XDG_RUNTIME_DIR:-/tmp}/nk-$BASHPID"; mkdir -p "$WORK"; cp -r "$kept/data-a" "$WORK/"; configs; serve; "$1" Ladybird; unserve
  [ "$fails" = 0 ] || { rm -rf "${WORK:?}/data-a"; cp -r "$WORK" "$kept/left-behind"; }; cp "$WORK"/*.raw "$kept/"; rm -rf "${WORK:?}"
}
for e in back restart left busy; do eval "lb_stuck_$e() { stuck_lady stuck_$e; }"; stuck_jobs+=" lb_stuck_$e"; done
long="$stuck_jobs $long"
if [ "${BASH_SOURCE[0]}" = "$0" ]; then together ${ONLY:-$stuck_jobs}; echo "$fails failed."; exit "$fails"; fi
