# Tools for testing the browser in a private, invisible desktop (browser-latency's bench). Source it.
# WORK: scratch folder. B: the browser to test. Never touches the real profile, keyring or desktop.
# Any number of scripts may run at the same time, each with its own WORK.
K=$(dirname "$(realpath "${BASH_SOURCE[0]}")"); P=$(realpath "$K/../..")
export WORK=${WORK:-/tmp/browser-tests} B=${B:-$P/target-dev/release/browser}
BENCH=$(realpath "$P/../browser-latency/bench/run.sh"); RAW=$(dirname "$BENCH")/../results/raw
fails=0; export KIT=${KIT:-kit-$$}
# The user plays games on this computer: everything here runs at low priority, and no run starts during a game (FORCE=1: it does).
[ "$(nice)" -ge 10 ] || renice -n 10 $$ > /dev/null
no_game() {   # the brackets: so that this does not find itself in another job
  local said; while [ "$FORCE" != 1 ] && pgrep -f 'Win64-Shippin[g]|easyantichea[t]|steam_ap[p]' > /dev/null; do [ -n "$said" ] || echo "a game is running, waiting" >&2; said=1; sleep 5; done
}
# How many browsers at a time: at most 4, so that the desktop stays usable, and fewer if the graphics card has
# little memory left (each takes 310 MB, Servo 480; 1000 stay free): without that memory a browser does not start.
jobs_now() {
  local free n most=${JOBS:-4}; free=$(nvidia-smi --query-gpu=memory.free --format=csv,noheader,nounits 2>/dev/null | head -1); n=$(((${free:-2500} - 1000) / 330))
  [ "$most" -lt "$n" ] && n=$most; echo $((n < 1 ? 1 : n > 4 ? 4 : n))
}
# config NAME LINES: a config folder with these settings, downloads going to WORK.
config() { mkdir -p "$WORK/cfg-$1/browser"; printf "$2" > "$WORK/cfg-$1/browser/settings.toml"; echo "XDG_DOWNLOAD_DIR=\"$WORK/downloads\"" > "$WORK/cfg-$1/user-dirs.dirs"; }
configs() { mkdir -p "$WORK/downloads"; config plain ''; config servo 'default_engine = "Servo"\n'; config glass 'glass = true\ntheme = "Dark"\n'; config http 'https_only = false\n'; }
configs
# serve: the test pages, on a free port: $U is their address, $PORT the port.
serve() {
  unserve; : > "$WORK/log"; rm -f "$WORK/port"; python3 "$K/server.py" "$K/pages" "$WORK/log" "$WORK/port" >/dev/null 2>&1 & echo $! > "$WORK/server.pid"
  for _ in $(seq 100); do [ -s "$WORK/port" ] && break; sleep .05; done; PORT=$(cat "$WORK/port"); U=http://sub.news.localhost:$PORT
}
unserve() { [ -f "$WORK/server.pid" ] && kill "$(cat "$WORK/server.pid")" 2>/dev/null; rm -f "$WORK/server.pid"; }
# go DATA CONFIG "command; command" ARGS...: one run of the browser; pages' reports are in $WORK/log.
# Commands are the probe's (move, click, key, type, wait, shot FILE ...) and steer.py's (until, served, exists, do, gone);
# @/ stands for WORK. The run's own logs: $WORK/run.* (with RUN=NAME in the bench's results instead).
go() {
  local d=$1 c=$2 me=$BASHPID steer; local run=${RUN:-$KIT-$me}; no_game; for l in log log.served; do : > "$WORK/$l"; done; steer=$(python3 "$K/steer.py" "$WORK" "$d" $me "$3"); shift 3
  "$BENCH" "$run" "script:$WORK/script" env XDG_DATA_HOME="$WORK/data-$d" XDG_CONFIG_HOME="$WORK/cfg-$c" PIDFILE="$WORK/pid" "$K/privatebus.sh" "$B" "$@" > "$WORK/bench.out" 2>&1
  kill "$steer" 2>/dev/null; grep -q '^probe exit 0' "$WORK/bench.out" || echo "the script did not run to its end" >> "$WORK/late"
  grep -am1 '^Error: ' "$RAW/$run.app.log" | cut -c1-120 >> "$WORK/late"
  # A run that did not go as its script expects says nothing, whatever its checks find.
  if [ -s "$WORK/late" ]; then echo "FAIL  a run of '$d', not in time: $(tr '\n' ';' < "$WORK/late")"; fails=$((fails + 1)); fi
  [ -n "$RUN" ] || for f in "$RAW/$run".*; do mv "$f" "$WORK/run.${f##*/"$run".}"; done
}
# Processes still there that belong to a data folder. After a run: $WORK/left, those there when its script ended.
left() { for e in /proc/[0-9]*/environ; do tr '\0' '\n' 2>/dev/null < "$e" | grep -qxF "XDG_DATA_HOME=$WORK/data-$1" && echo "${e//[!0-9]/}"; done 2>/dev/null; }
check() { if [ "$2" = "$3" ]; then echo "ok    $1"; else echo "FAIL  $1: got '$2', want '$3'"; fails=$((fails+1)); fi; }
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
}
# together JOB...: functions that each do a few runs, side by side (at most JOBS, those in $long first): each has
# its own folder WORK/JOB with a copy of data-a (except those in $new, which start without), web server and
# desktop, and starts when its window is there (SETTLE). Then shows what they said, in this order, and adds up `fails`.
together() {
  local j n most; trap 'stop; exit 130' INT TERM
  no_game; most=$(jobs_now); rm -f "$WORK/seeded"; (seed; touch "$WORK/seeded") > "$WORK/seed.txt" 2>&1 &
  for j in $(for j in "$@"; do case " $new | $long " in *" $j "*"|"*) echo "1 $j";; *"|"*" $j "*) echo "2 $j";; *) echo "3 $j";; esac; done | sort -s -k1,1 | cut -c3-); do
    while [ "$(jobs -rp | wc -l)" -ge "$most" ]; do wait -n; done; no_game
    rm -rf "${WORK:?}/$j"; mkdir -p "$WORK/$j"
    (
      trap - INT TERM; export SETTLE=.5
      if [[ " $new " != *" $j "* ]]; then until [ -f "$WORK/seeded" ]; do sleep .1; done; cp -r --reflink=auto "$WORK/data-a" "$WORK/$j/"; fi
      WORK=$WORK/$j; fails=0; configs; serve; trap unserve EXIT; s=$SECONDS; "$j"; echo $fails > "$WORK/fails"; echo $((SECONDS - s)) > "$WORK/seconds"
    ) > "$WORK/$j.txt" 2>&1 &
  done
  wait; trap - INT TERM; grep FAIL "$WORK/seed.txt" && fails=$((fails + 1))
  for j in "$@"; do cat "$WORK/$j.txt"; n=$(cat "$WORK/$j/fails" 2>/dev/null) || { echo "FAIL  $j did not finish"; n=1; }; fails=$((fails + n)); done
}
# Everything this shell started, and what that started.
stop() { local all=() new=($(jobs -p)); while [ ${#new[@]} -gt 0 ]; do all+=("${new[@]}"); new=($(for p in "${new[@]}"; do cat /proc/$p/task/*/children; done 2>/dev/null)); done; kill "${all[@]}" 2>/dev/null; sleep 1; rm -f "$RAW/$KIT"-*; }
# sheet WIDTH SHOT...: $WORK/sheet.png, two in a row.
sheet() { python3 - "$WORK" "$@" <<'PY'
import sys
from PIL import Image
S,w,n=sys.argv[1],int(sys.argv[2]),sys.argv[3:]; h=w*9//16
c=Image.new('RGB',(2*w+10 if len(n)>1 else w,-(-len(n)//2)*(h+10)-10),(255,0,255))
for i,f in enumerate(n): c.paste(Image.frombytes('RGB',(2560,1440),open(f'{S}/{f}.raw','rb').read()).resize((w,h),Image.LANCZOS),((i%2)*(w+10),(i//2)*(h+10)))
c.save(S+'/sheet.png')
PY
}
