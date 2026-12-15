# Tools for testing the browser in a private, invisible desktop (browser-latency's bench). Source it.
# WORK: scratch folder. B: the browser to test. Never touches the real profile, keyring or desktop.
K=$(dirname "$(realpath "${BASH_SOURCE[0]}")"); P=$(realpath "$K/../..")
WORK=${WORK:-/tmp/browser-tests}; B=${B:-$P/target-dev/release/browser}
BENCH=$(realpath "$P/../browser-latency/bench/run.sh"); RAW=$(dirname "$BENCH")/../results/raw
U=http://sub.news.localhost:8123
mkdir -p "$WORK/downloads"
# config NAME LINES: a config folder with these settings, downloads going to WORK.
config() { mkdir -p "$WORK/cfg-$1/browser"; printf "$2" > "$WORK/cfg-$1/browser/settings.toml"; echo "XDG_DOWNLOAD_DIR=\"$WORK/downloads\"" > "$WORK/cfg-$1/user-dirs.dirs"; }
config plain ''; config servo 'default_engine = "Servo"\n'; config glass 'glass = true\ntheme = "Dark"\n'; config http 'https_only = false\n'
serve() { unserve; : > "$WORK/log"; python3 "$K/server.py" "$K/pages" "$WORK/log" >/dev/null 2>&1 & echo $! > "$WORK/server.pid"; sleep .4; }
unserve() { [ -f "$WORK/server.pid" ] && kill "$(cat "$WORK/server.pid")" 2>/dev/null; rm -f "$WORK/server.pid"; }
# go DATA CONFIG "command; command" ARGS...: one run of the browser; pages' reports are in $WORK/log.
# Commands are the probe's (move, click, key, type, wait, shot FILE ...); @/ stands for WORK.
go() {
  local d=$1 c=$2; echo "$3" | tr ';' '\n' | sed "s/^ *//; s#@/#$WORK/#g" > "$WORK/script"; shift 3; : > "$WORK/log"
  "$BENCH" "${RUN:-kit}" "script:$WORK/script" env XDG_DATA_HOME="$WORK/data-$d" XDG_CONFIG_HOME="$WORK/cfg-$c" "$K/privatebus.sh" "$B" "$@" > "$WORK/bench.out" 2>&1
}
# Processes still there that belong to a data folder.
left() { for e in /proc/[0-9]*/environ; do tr '\0' '\n' 2>/dev/null < "$e" | grep -qxF "XDG_DATA_HOME=$WORK/data-$1" && echo "${e//[!0-9]/}"; done 2>/dev/null; }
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
