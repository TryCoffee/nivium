# Tools for testing the browser in a private, invisible desktop (browser-latency's bench). Source it.
# WORK: scratch folder. B: the browser to test. Never touches the real profile, keyring or desktop.
# Any number of scripts may run at the same time, each with its own WORK.
K=$(dirname "$(realpath "${BASH_SOURCE[0]}")"); P=$(realpath "$K/../..")
export WORK=${WORK:-/tmp/browser-tests} B=${B:-$P/target-fp/release/browser}
BENCH=$(realpath "$P/../browser-latency/bench/run.sh"); RAW=$(dirname "$BENCH")/../results/raw
fails=0; export KIT=${KIT:-kit-$$}
# The user plays games on this computer: everything here runs at low priority, and no run starts during a game (FORCE=1: it does).
[ "$(nice)" -ge 10 ] || renice -n 10 $$ > /dev/null
no_game() {   # the brackets: so that this does not find itself in another job
  local said; while [ "$FORCE" != 1 ] && pgrep -f 'Win64-Shippin[g]|easyantichea[t]|steam_ap[p]' > /dev/null; do [ -n "$said" ] || echo "a game is running, waiting" >&2; said=1; sleep 5; done
}
# At most 2 desktops at a time, counting other test desktops on this computer (JOBS: more only when the user asks for it).
# With more, and the user's own programs, the graphics driver ran out of channels (not memory): Xwayland died, and on
# 2026-12-16 the driver hung for the user's real desktop.
JOBS=${JOBS:-2}
# Test desktops on this computer, by their command line: sway may set its own priority, so the system hides its environment.
desktops() { pgrep -cxf 'sway --unsupported-gpu -c /tmp/latency\.[^ ]*'; }
nv_errors() { sudo -u claude sudo dmesg 2>/dev/null | grep -c 'GspRmAlloc failed\|NV_ERR'; }
# The first script started sets these; the scripts and jobs it starts share them.
export KIT_PID=${KIT_PID:-$$} KIT_ROOT=${KIT_ROOT:-$WORK} KIT_START=${KIT_START:-$(date +%s)}
[ -n "$KIT_NV" ] || { export KIT_NV; KIT_NV=$(nv_errors); rm -f "$KIT_ROOT/stopped"; }
# guard: before every group of jobs and every run. Stops everything at once, no retry, if the graphics driver reports
# errors (dmesg) that were not there when the kit started, if an Xwayland or sway crashed since then, if someone else
# uses the graphics card (more than 5500 MiB in use, or KIT_CARD), or if the folder the kit writes in (KIT_SPACE: the one WORK is in)
# holds more than 3 GB: it lies in a temporary folder with a quota that every program of the user shares. Waits while a game runs.
export KIT_SPACE=${KIT_SPACE:-$(dirname "$KIT_ROOT")}
guard() {
  local why= used size; no_game
  size=$(du -sm "$KIT_SPACE" 2>/dev/null | cut -f1); [ "${size:-0}" -gt 3072 ] && why="$KIT_SPACE holds ${size} MB, more than 3 GB"
  [ -z "$why" ] && [ "$(nv_errors)" -gt "$KIT_NV" ] && why="the graphics driver reports errors (dmesg: GspRmAlloc failed / NV_ERR)"
  [ -z "$why" ] && coredumpctl list -q --no-pager --since "@$KIT_START" 2>/dev/null | awk '$NF ~ /(Xwayland|sway)$/' | grep -q . && why="Xwayland or sway crashed: $(coredumpctl list -q --no-pager --since "@$KIT_START" | awk '$NF ~ /(Xwayland|sway)$/ {print $2, $5, $NF}' | tr '\n' ' ')"
  used=$(nvidia-smi --query-gpu=memory.used --format=csv,noheader,nounits 2>/dev/null | head -1)
  [ -z "$why" ] && [ "${used:-0}" -gt ${KIT_CARD:-5500} ] && why="$used MiB of the graphics card are in use: someone else uses it"
  [ -z "$why" ] || stop_all "$why"
}
# stop_all WHY: kills every run of this kit and ends it, saying why.
stop_all() {
  local me=$BASHPID p n; echo "$1" >> "$KIT_ROOT/stopped"; echo "STOPPED  $1" >&2
  # Everything under the kit, and what got away from it (helpers that left the tree) but works in its folder.
  victims() {
    { tree $KIT_PID | tr ' ' '\n'
      for p in /proc/[0-9]*/environ; do tr '\0' '\n' 2>/dev/null < "$p" | grep -qE "^WORK=$KIT_ROOT(/|\$)" && echo "${p//[!0-9]/}"; done 2>/dev/null
    } | grep -vxE "$KIT_PID|$me|$BASHPID" | sort -u
  }
  kill $(victims) 2>/dev/null; sleep 2
  for n in 1 2 3 4 5; do p=$(victims); [ -n "$p" ] || break; kill -9 $p 2>/dev/null; sleep 1; done
  rm -f "$RAW/$KIT"-*
  # What the killed runs leave: the bench's folders, with the document portal's mount.
  for p in /tmp/latency.*; do grep -qF "$KIT_ROOT" "$p/session.sh" 2>/dev/null && { fusermount3 -u "$p/doc" 2>/dev/null; rm -rf "$p"; }; rmdir "$p/doc" "$p" 2>/dev/null; done
  kill -TERM "$KIT_PID" 2>/dev/null; exit 99
}
# The processes under these.
tree() { local all=() new=("$@"); while [ ${#new[@]} -gt 0 ]; do all+=("${new[@]}"); new=($(for p in "${new[@]}"; do cat /proc/$p/task/*/children; done 2>/dev/null)); done; echo "${all[@]}"; }
# Whether the run's desktop failed, not the browser: its Xwayland or sway crashed, it hung, or a picture is all black
# (the first picture, taken once the page reported in).
# Says why, in WORK/desktop; then everything stops (no retries).
desktop_failed() {
  local d why= p since=$1 found; d=$(cat "$WORK/pid.desktop" 2>/dev/null)
  for p in $(coredumpctl list -q --no-pager --since "@$since" 2>/dev/null | awk '$NF ~ /(Xwayland|sway)$/ {print $5}'); do
    [ -n "$d" ] && journalctl -q --no-pager -o verbose COREDUMP_PID="$p" 2>/dev/null | grep -qxE " *XDG_RUNTIME_DIR=$d" && why+="$(coredumpctl list -q --no-pager "$p" | awk '{print $NF}' | xargs basename) crashed; "
  done
  found=$(grep -aoEm1 'GL_OUT_OF_MEMORY|Fatal server error|failed to create renderer|Could not initialize EGL' "$WORK/run.sway.log" 2>/dev/null) && why+="the desktop's log says $found; "
  grep -aqE 'GraphicsCreationFailed|GraphicsAdapterNotFound' "$WORK/run.app.log" 2>/dev/null && why+="no graphics for the browser; "
  [ -f "$WORK/hung" ] && why+="it hung before the script began; "
  python3 -c '
import os,sys
for l in open(sys.argv[1]):
    # Only the picture taken when the page had reported in (first.raw, from steer.py): later ones may be black because the
    # script closed the browser (Ctrl+Q, the X of a window, the last tab).
    f=l.split(" ",1)[1].strip() if l.startswith("shot") else ""
    if f.endswith("/first.raw") and os.path.isfile(f) and max(open(f,"rb").read()) < 12: print(f); sys.exit(0)
sys.exit(1)' "$WORK/script" > "$WORK/black" && why+="a picture is all black ($(basename "$(cat "$WORK/black")"): the desktop or the browser drew nothing); "
  [ -n "$why" ] || return 1; echo "$why" >> "$WORK/desktop"
}
# config NAME LINES: a config folder with these settings, downloads going to WORK.
# The update check (once a day, a minute after the start, to GitHub) is off unless the lines say otherwise.
config() { mkdir -p "$WORK/cfg-$1/browser"; local off='check_updates = false\n'; [[ "$2" == *check_updates* ]] && off=; printf "$off$2" > "$WORK/cfg-$1/browser/settings.toml"; echo "XDG_DOWNLOAD_DIR=\"$WORK/downloads\"" > "$WORK/cfg-$1/user-dirs.dirs"; }
configs() { mkdir -p "$WORK/downloads"; config plain ''; config gecko 'default_engine = "Gecko"\n'; config lady 'default_engine = "Ladybird"\n'; config glass 'glass = true\ntheme = "Dark"\n'; config http 'https_only = false\n'; }
configs
# serve: the test pages, on a free port: $U is their address, $PORT the port.
serve() {
  unserve; : > "$WORK/log"; rm -f "$WORK/port"; python3 "$K/server.py" "$K/pages" "$WORK/log" "$WORK/port" >/dev/null 2>&1 & echo $! > "$WORK/server.pid"
  for _ in $(seq 600); do [ -s "$WORK/port" ] && break; sleep .05; done; PORT=$(cat "$WORK/port" 2>/dev/null); U=http://sub.news.localhost:$PORT
  # Without it the pages' address has no port, and the browser asks port 80: on this computer a real web server answers there.
  [ -n "$PORT" ] || { echo "FAIL  the test pages' server did not start in 30 s ($WORK)"; fails=$((fails + 1)); exit 1; }
}
unserve() { [ -f "$WORK/server.pid" ] && kill "$(cat "$WORK/server.pid")" 2>/dev/null; rm -f "$WORK/server.pid"; }
# go DATA CONFIG "command; command" ARGS...: one run of the browser; pages' reports are in $WORK/log.
# Commands are the probe's (move, click, key, type, wait, shot FILE ...) and steer.py's (until, served, exists, do, tap ..., gone);
# @/ stands for WORK. The run's own logs: $WORK/run.* (with RUN=NAME in the bench's results instead).
go() {
  [ -e "$KIT_ROOT/stopped" ] && exit 99   # nothing starts after a stop
  local d=$1 c=$2 me=$BASHPID steer; local run=${RUN:-$KIT-$me}; guard; for l in log log.served; do : > "$WORK/$l"; done; steer=$(python3 "$K/steer.py" "$WORK" "$d" $me "$3"); shift 3
  # One start at a time on this computer, for every copy of this kit, and only while there are fewer than JOBS test desktops,
  # whoever runs them. The lock is held until this one can be counted.
  local lock; exec {lock}> "$RAW/../desktops.lock"; flock "$lock"
  if [ "$(desktops)" -ge "$JOBS" ]; then while [ "$(desktops)" -ge "$JOBS" ]; do sleep 1; done; guard; fi
  local start; start=$(date +%s); rm -f "$WORK/pid" "$WORK/pid.desktop" "$WORK/hung" "$WORK/black" "$WORK/first.raw"
  # NO_NETLOG: a run that measures time.
  local net="$WORK/net-$me.json"; [ -n "$NO_NETLOG" ] || [[ "$*" = *--log-net-log=* ]] || set -- "$@" --log-net-log="$net"
  "$BENCH" "$run" "script:$WORK/script" env XDG_DATA_HOME="$WORK/data-$d" XDG_CONFIG_HOME="$WORK/cfg-$c" PIDFILE="$WORK/pid" "$K/privatebus.sh" "$B" "$@" > "$WORK/bench.out" 2>&1 {lock}>&- & local bench=$!
  for _ in $(seq 200); do { [ -f "$WORK/pid.desktop" ] || ! kill -0 $bench 2>/dev/null; } && break; sleep .1; done; exec {lock}>&-
  # The script must begin within 40 s: a desktop whose Xwayland died hangs before that.
  for _ in $(seq 400); do { [ -f "$RAW/$run.probe.log" ] || ! kill -0 $bench 2>/dev/null; } && break; sleep .1; done
  if [ ! -f "$RAW/$run.probe.log" ] && kill -0 $bench 2>/dev/null; then touch "$WORK/hung"; kill $(tree $bench) 2>/dev/null; sleep 2; kill -9 $(tree $bench) 2>/dev/null; fi
  wait $bench; kill "$steer" 2>/dev/null; grep -q '^probe exit 0' "$WORK/bench.out" || echo "the script did not run to its end" >> "$WORK/late"
  grep -am1 '^Error: ' "$RAW/$run.app.log" 2>/dev/null | cut -c1-120 >> "$WORK/late"
  [ -n "$RUN" ] || for f in "$RAW/$run".*; do [ -e "$f" ] && mv "$f" "$WORK/run.${f##*/"$run".}"; done
  # The bench's folder: it cannot delete it while the document portal's mount is still there.
  local desk; desk=$(cat "$WORK/pid.desktop" 2>/dev/null); [[ "$desk" = /tmp/latency.* ]] && for _ in $(seq 30); do rmdir "$desk/doc" "$desk" 2>/dev/null; [ -d "$desk" ] || break; sleep .1; done
  desktop_failed "$start" && stop_all "the desktop failed in a run of '$d' ($WORK): $(tail -1 "$WORK/desktop")"
  [ -f "$net" ] && { python3 "$K/netlog.py" "$net" >> "$WORK/outside"; rm -f "$net"; }
  # A run that did not go as its script expects says nothing, whatever its checks find.
  if [ -s "$WORK/late" ]; then echo "FAIL  a run of '$d', not in time: $(tr '\n' ';' < "$WORK/late")"; fails=$((fails + 1)); fi
}
# mark NAME: a command that puts the line "mark NAME" among the pages' reports; between A B: the reports between two marks.
mark() { echo "sleep .3; echo 'mark $1' >> '$WORK/log'" > "$WORK/mark-$1"; echo "do @/mark-$1"; }
between() { awk -v a="mark $1" -v b="mark $2" '$0 == b {on=0} on {print} $0 == a {on=1}' "$WORK/log"; }
# window WIDTH HEIGHT: a script (for `do @/window-W-H`) that makes the browser's window that size, at the top left.
window() { echo "swaymsg \"[pid=\$(cat '$WORK/pid')] floating enable, resize set $1 $2, move position 0 0\" > /dev/null" > "$WORK/window-$1-$2"; }
# Processes still there that belong to a data folder. After a run: $WORK/left, those there when its script ended.
left() { for e in /proc/[0-9]*/environ; do tr '\0' '\n' 2>/dev/null < "$e" | grep -qxF "XDG_DATA_HOME=$WORK/data-$1" && echo "${e//[!0-9]/}"; done 2>/dev/null; }
# WHO: said before each (one engine of several).
check() { if [ "$2" = "$3" ]; then echo "ok    $WHO$1"; else echo "FAIL  $WHO$1: got '$2', want '$3'"; fails=$((fails+1)); fi; }
# How many of the pages' reports match; contain this text; whether one does.
count() { grep -acE "$1" "$WORK/log"; }
times() { grep -acF "$1" "$WORK/log"; }
has() { grep -aqF "$1" "$WORK/log" && echo yes || echo no; }
# A used profile with all filter lists in use, $WORK/data-a; made once.
seed() {
  cat > "$WORK/lists" <<'SH'
cd "$(dirname "$0")/data-a/browser/filters" 2>/dev/null && [ -f scripts.json ] || exit 1
lists=$(grep -oE 'list-[0-9a-f]+\.txt' in-use.json); [ -n "$lists" ] && for l in $lists; do [ -f "$l" ] || exit 1; done
SH
  bash "$WORK/lists" && return
  echo "for _ in \$(seq 120); do bash '$WORK/lists' && exit; sleep .2; done; exit 1" > "$WORK/listed"
  serve; SETTLE=.5 go a plain "do @/listed; wait 1000" $U/ok.js; unserve
  # The run ends by killing the browser: to the next one that is a crash, with a tab to bring back.
  rm -f "$WORK/data-a/browser/session.json"
}
# together JOB...: functions that each do a few runs, side by side (at most JOBS, those in $long first): each has
# its own folder WORK/JOB with a copy of data-a (except those in $new, which start without), web server and
# desktop, and starts when its window is there (SETTLE). Then shows what they said, in this order, and adds up `fails`.
together() {
  local j n; trap 'stop; [ -s "$KIT_ROOT/stopped" ] && echo "STOPPED  $(head -1 "$KIT_ROOT/stopped")"; exit 99' INT TERM
  guard; rm -f "$WORK/seeded"
  # The profile with the lists comes first, and counts like any job; those in $new need none and may run beside it.
  for j in _seed $(for j in "$@"; do case " $new | $long " in *" $j "*"|"*) echo "1 $j";; *"|"*" $j "*) echo "2 $j";; *) echo "3 $j";; esac; done | sort -s -k1,1 | cut -c3-); do
    while [ "$(jobs -rp | wc -l)" -ge "$JOBS" ] || [ "$(desktops)" -ge "$JOBS" ]; do sleep 1; done; guard
    if [ "$j" = _seed ]; then (seed; touch "$WORK/seeded") > "$WORK/seed.txt" 2>&1 & else job "$j" & fi
  done
  wait; trap - INT TERM; [ -s "$KIT_ROOT/stopped" ] && { echo "STOPPED  $(head -1 "$KIT_ROOT/stopped")"; exit 99; }
  grep FAIL "$WORK/seed.txt" && fails=$((fails + 1))
  for j in "$@"; do cat "$WORK/$j.txt"; n=$(cat "$WORK/$j/fails" 2>/dev/null) || { echo "FAIL  $j did not finish"; n=1; }; fails=$((fails + n)); done
}
# job NAME: one job of `together`, in WORK/NAME, what it says in WORK/NAME.txt.
job() {
  rm -rf "${WORK:?}/$1"; mkdir -p "$WORK/$1"
  (
    trap - INT TERM; export SETTLE=.5
    if [[ " $new " != *" $1 "* ]]; then until [ -f "$WORK/seeded" ]; do sleep .1; done; cp -r --reflink=auto "$WORK/data-a" "$WORK/$1/"; fi
    WORK=$WORK/$1; fails=0; configs; serve; trap unserve EXIT; s=$SECONDS; "$1"; at_home "$1"; echo $fails > "$WORK/fails"; echo $((SECONDS - s)) > "$WORK/seconds"
    [ "$fails" = 0 ] && tidy
  ) > "$WORK/$1.txt" 2>&1
}
# at_home JOB: Chromium has spoken to nobody but the kit's server, the hosts of the filter lists (a new profile fetches them),
# and those that the job's pages are about ($outside: "JOB HOST;").
lists='easylist\.to|easylist-downloads\.adblockplus\.org|secure\.fanboy\.co\.nz|raw\.githubusercontent\.com|ublockorigin\.github\.io'
outside='cr_protected storage\.googleapis\.com|cwip-shaka-proxy\.appspot\.com;trackers code\.jquery\.com;sockets code\.jquery\.com|www\.wikipedia\.org;no_https (.*\.)?neverssl\.com;'   # Google's public test clip for Widevine; what the test pages ask for
at_home() {
  local known; known=$(tr ';' '\n' <<< "$outside" | awk -v j="$1" '$1 == j {printf "|%s", $2}')
  local met; met=$(sort -u "$WORK/outside" 2>/dev/null | grep -vE "^[0-9]+ [A-Z]+ [a-z]+://(127\.0\.0\.1|$lists$known)(:[0-9]+)?/" | cut -c1-150 | paste -sd' '); [ -z "$met" ] || check "Chromium speaks to nobody else" "$met" ""
}
# tidy: what a job that passed leaves: its pictures as small PNGs (for the contact sheets), its reports and checks' files;
# no raw pictures, profiles, configurations or logs of the browser (a failed job keeps all of it, as evidence).
tidy() {
  python3 - "$WORK" <<'PY'
import glob, os, sys
from PIL import Image
for f in glob.glob(sys.argv[1] + '/*.raw'):
    name = os.path.basename(f)
    if not (name.startswith('look-') or name == 'first.raw'):
        Image.frombytes('RGB', (2560, 1440), open(f, 'rb').read()).resize((1280, 720), Image.LANCZOS).save(f[:-4] + '.png')
    os.remove(f)
PY
  rm -rf "${WORK:?}"/data-* "$WORK"/cfg-* "$WORK"/run.* "$WORK"/gate-* "$WORK/downloads"
}
# Everything this shell started, and what that started.
stop() { kill $(tree $(jobs -p)) 2>/dev/null; sleep 1; rm -f "$RAW/$KIT"-*; }
# sheet WIDTH SHOT...: $WORK/sheet.png, two in a row.
sheet() { python3 - "$WORK" "$@" <<'PY'
import sys
from PIL import Image
S,w,n=sys.argv[1],int(sys.argv[2]),sys.argv[3:]; h=w*9//16
c=Image.new('RGB',(2*w+10 if len(n)>1 else w,-(-len(n)//2)*(h+10)-10),(255,0,255))
import os
pic=lambda f: Image.frombytes('RGB',(2560,1440),open(f'{S}/{f}.raw','rb').read()) if os.path.exists(f'{S}/{f}.raw') else Image.open(f'{S}/{f}.png').convert('RGB')
for i,f in enumerate(n): c.paste(pic(f).resize((w,h),Image.LANCZOS),((i%2)*(w+10),(i//2)*(h+10)))
c.save(S+'/sheet.png')
PY
}
# password_in NAME-OF-THE-SETTINGS DATA: a login typed, kept, and filled on the next visit.
password_in() {
  go $2 $1 "served 15 /login.html; wait 2500; move 260 160; click; wait 300; type me@test.pl; move 260 210; click; wait 300; type hunter2!; key 28; wait 2500; shot @/keep.raw; move 352 219; click; wait 2500; ctrl 38; wait 300; type $U/login.html; key 28; wait 3000; move 260 160; click; wait 1200; shot @/offer.raw; move 300 225; click; wait 800; key 28; wait 3000; ctrl 16; gone 8" $U/login.html
  check "$3password saved and filled" "$(count 'form sent me@test.pl / hunter2!')" 2
  check "$3password file sealed" "$(grep -c hunter "$WORK/data-$2/browser/passwords")" 0
  # A new one made up, not kept; then the first page zoomed: the list is under the field all the same.
  go $2 $1 "served 15 /signup.html; wait 1500; move 260 160; click; wait 300; type new@test.pl; move 260 210; click; wait 900; tap 0 90 1280 400 Use a strong password; wait 700; key 28; wait 2000; move 367 128; click; wait 300; ctrl 38; wait 300; type $U/login.html; key 28; wait 2000; ctrl 13; wait 300; ctrl 13; wait 300; ctrl 13; wait 900; move 260 185; click; wait 1000; move 300 228; click; wait 700; key 28; wait 2000; ctrl 16; gone 8" $U/signup.html
  check "$3a password made up, the same in both fields" "$(grep -a 'signed up' "$WORK/log")" "signed up new@test.pl, 20 letters, the same again"
  check "$3filled in a zoomed page" "$(count 'form sent me@test.pl / hunter2!')" 1
}
