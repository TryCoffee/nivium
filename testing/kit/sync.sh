#!/bin/bash
# Sync between two profiles, over a sync server of its own (server/). Both browsers are in one test desktop, on two
# workspaces. usage: [WORK=dir] [B=browser] [JOBS=n] sync.sh. SYNC: the server's program. Exit code: how many failed.
. "$(dirname "$(realpath "${BASH_SOURCE[0]}")")/lib.sh"
SYNC=${SYNC:-$P/server/target/release/nivium-sync}
S() { python3 "$K/screen.py" "$@"; }
Y() { python3 "$K/sync.py" "$@"; }
# The server, in WORK/srv, on a free port: $HERE is its address, $PASSWORD its password.
sync_server() {
  HERE=127.0.0.1:$(python3 -c 'import socket; s = socket.socket(); s.bind(("127.0.0.1", 0)); print(s.getsockname()[1])')
  echo "'$SYNC' --data '$WORK/srv' --listen $HERE >> '$WORK/srv.log' 2>&1 < /dev/null & echo \$! > '$WORK/srv.pid'" > "$WORK/srv-start"
  echo "kill \$(cat '$WORK/srv.pid')" > "$WORK/srv-stop"
  bash "$WORK/srv-start"; for _ in $(seq 50); do grep -q listening "$WORK/srv.log" && break; sleep .1; done; PASSWORD=$("$SYNC" password --data "$WORK/srv")
}
sync_file() { echo "$WORK/data-$1/browser/${2:-places}.json"; }
sync_toml() { echo "$WORK/cfg-$1/browser/settings.toml"; }
sync_titles() { python3 "$K/bookmarks.py" "$(sync_file "$1")" | cut -f1 | sort | tr '\n' ';'; }
# script NAME LINES: something to do in the test desktop; when: how long it takes until FILE has TEXT, into WORK/when-NAME.
sync_script() { echo "$2" > "$WORK/$1"; }
sync_when() { sync_script "$1" "python3 '$K/sync.py' wait $2 '$3' '$4' > '$WORK/when-$1'"; }
sync_soon() { python3 -c 'import sys; t = sys.argv[1]; print("yes" if t != "never" and t and float(t) <= float(sys.argv[2]) else "no, after " + t)' "$(cat "$WORK/when-$1")" "$2"; }
# Two profiles that differ in bookmarks and settings; `a` is the run's own, `b` the second browser. B: starts it, on workspace 2.
sync_two() {
  [ -x "$SYNC" ] || { echo "FAIL  no sync server: cargo build --release --manifest-path server/Cargo.toml --target-dir server/target"; fails=$((fails + 1)); return 1; }
  sync_server; cp -r "$WORK/data-a" "$WORK/data-b"
  python3 "$K/bookmarks.py" "$(sync_file a)" make '{"folders":[[1,"Work",0]],"bookmarks":[["Both","https://both.example/",0],["Only A","https://a.example/",1]]}'
  python3 "$K/bookmarks.py" "$(sync_file b)" make '{"folders":[[5,"Work",0]],"bookmarks":[["Only B","https://b.example/",5],["Both","https://both.example/",0]]}'
  config a "$own"'https_only = false\nsearch = "Ecosia"\ncompact = false\ntrackers_allowed = ["a.example"]\n'; config b "$own"'https_only = false\nsearch = "Google"\ncompact = true\ntrackers_allowed = ["b.example"]\n'
  sync_script b-start "swaymsg workspace 2 > /dev/null; python3 '$K/sync.py' second \$(cat '$WORK/pid') '$WORK' b b '$K/privatebus.sh' '$B' '$U/win.html?n=B'"
  sync_b_end; sync_script to-a "swaymsg workspace 1 > /dev/null"; sync_script to-b "swaymsg workspace 2 > /dev/null"
}
# The second browser goes before its desktop does, at once: a Gecko whose display is gone calls that a crash.
sync_b_end() { { declare -f left; echo "WORK='$WORK'; kill -9 \$(left b); exit 0"; } > "$WORK/b-end"; }
sync_end() { bash "$WORK/srv-stop"; kill $(left b) 2>/dev/null; }
OPEN_SYNC="ctrl 38; wait 300; type browser://settings/sync; key 28; wait 1500"
SYNC_PAGE="980 110 900 1300"
OPEN_HISTORY="ctrl 38; wait 300; type browser://settings/history; key 28; wait 1500"; HISTORY_FIND=211; HISTORY_X="1781 289"
sync_pair() {   # all by hand: set up, the code, join; then changes on one arrive on the other
  sync_two || return
  sync_when added 30 "$(sync_file a)" "mark:win.html?n=B"; sync_when gone 30 "$(sync_file a)" "!https://both.example/"; sync_when set 30 "$(sync_toml a)" "restore_tabs = true"
  sync_when tabs 40 "$WORK/log.served" "win.html?n=C"; sync_when joined 30 "$(sync_file b)" "https://a.example/"
  sync_script code "wl-paste -n > '$WORK/code'"
  go a a "until 15 win A loaded; wait 800; $OPEN_SYNC; shot @/off.raw
    ; move 1584 354; click; type $HERE; move 1584 406; click; type wrong-password; key 28; wait 2500; shot @/wrong.raw
    ; ctrl 30; type $PASSWORD; key 28; wait 2500; shot @/on.raw
    ; tap $SYNC_PAGE Show the code; wait 700; shot @/code.raw; tap $SYNC_PAGE Copy; wait 500; do @/code
    ; do @/b-start; until 20 win B loaded; wait 1500; $OPEN_SYNC; move 1584 574; click; ctrl 47; wait 300; key 28; do @/joined; wait 1500; shot @/joined.raw
    ; ctrl 20; wait 800; type $U/win.html?n=C; key 28; until 10 win C loaded; ctrl 32; wait 900; key 28; wait 300; move 100 24; click; wait 600; ctrl 32; wait 900; key 28; do @/added
    ; ctrl 38; wait 300; type browser://settings/general; key 28; wait 1500; flip $SYNC_PAGE Bring tabs back; do @/set
    ; ctrl 38; wait 300; type browser://settings/bookmarks; key 28; wait 1500; shot @/marks-b.raw
    ; wait 14000; do @/to-a; wait 800; $OPEN_SYNC; shot @/others.raw; tap $SYNC_PAGE Show tabs; wait 800; shot @/tabs.raw
    ; do @/b-end; ctrl 16; gone 4" "$U/win.html?n=A"
  sync_end
  check "set up: a wrong password is told" "$(S many "$WORK/wrong.raw" "That is not the server's password." $SYNC_PAGE)" 1
  check "set up" "$(S many "$WORK/on.raw" "Up to date" $SYNC_PAGE) $(S many "$WORK/code.raw" "Hide the code" $SYNC_PAGE)" "1 1"
  check "the code: the address and the secret" "$(grep -cE "^http://$HERE/#([a-z2-9]{4}-){8}[a-z2-9]{4}\$" "$WORK/code")" 1
  check "joined with it" "$(S many "$WORK/joined.raw" "Up to date" $SYNC_PAGE) $(sync_soon joined 8)" "1 yes"
  check "bookmarks: together, in one folder Work" "$(sync_titles a)" "Both;Tab B;Tab C;Work/Only A;Work/Only B;"
  check "and the same on both" "$(sync_titles b)" "$(sync_titles a)"
  check "a new bookmark is on the other computer within 7 s" "$(sync_soon added 7)" yes
  check "a changed setting, too" "$(sync_soon set 7)" yes
  check "who joins gets the others' settings, not what is one computer's own" "$(grep -E '^(search|compact) ' "$(sync_toml b)" | tr '\n' ' ')" 'search = "Ecosia" compact = true '
  check "lists are put together" "$(for c in a b; do python3 -c 'import sys, tomllib; print(*sorted(tomllib.load(open(sys.argv[1], "rb"))["trackers_allowed"]))' "$(sync_toml $c)"; done | tr '\n' ' ')" "a.example b.example a.example b.example "
  check "the other's tabs" "$(S many "$WORK/tabs.raw" "Hide tabs" $SYNC_PAGE) $(S many "$WORK/tabs.raw" "Tab C" $SYNC_PAGE)" "1 1"
  check "only the user may read the secret" "$(stat -c %a "$(sync_file a sync)")" 600
  check "nothing readable on the server" "$(grep -rlaE 'example|win.html|Ecosia' "$WORK/srv" | wc -l) $(find "$WORK/srv" -name 'bookmarks@*' | wc -l)" "0 1"
  echo "      a bookmark took $(cat "$WORK/when-added") s, a setting $(cat "$WORK/when-set") s, joining $(cat "$WORK/when-joined") s"
}
sync_trouble() {   # the server goes away and comes back; one computer deletes everything; the other stops; quitting while a request waits
  sync_two || return
  Y join "$HERE" "$PASSWORD" "$WORK/data-a:Desk" "$WORK/data-b:Laptop"
  sync_when first 25 "$(sync_file b)" "https://a.example/"; sync_when back 30 "$(sync_file a)" "mark:win.html?n=B"
  go a a "until 15 win A loaded; do @/b-start; until 20 win B loaded; do @/first; wait 1000
    ; do @/srv-stop; ctrl 32; wait 900; key 28; wait 300; $OPEN_SYNC; wait 1500; shot @/offline.raw
    ; do @/srv-start; tap $SYNC_PAGE Try again; do @/back; wait 1000; shot @/online.raw
    ; tap $SYNC_PAGE >Delete; wait 600; shot @/sure.raw; tap $SYNC_PAGE Delete for good; wait 2000; shot @/deleted.raw
    ; do @/to-a; wait 500; $OPEN_SYNC; shot @/gone.raw; tap $SYNC_PAGE >Stop; wait 1000; shot @/stopped.raw
    ; do @/b-end; ctrl 16; gone 4" "$U/win.html?n=A"
  sync_end
  check "both start in sync" "$(sync_soon first 15)" yes
  check "without the server: said, with Try again" "$(S many "$WORK/offline.raw" "Not up to date" $SYNC_PAGE) $(S many "$WORK/offline.raw" "Try again" $SYNC_PAGE)" "1 1"
  check "it is back: what was missed arrives" "$(sync_soon back 12) $(S many "$WORK/online.raw" "Up to date" $SYNC_PAGE)" "yes 1"
  check "the other computer, by its name" "$(S many "$WORK/online.raw" Desk $SYNC_PAGE)" 1
  check "delete everything: asks once more, then sync is off" "$(S many "$WORK/sure.raw" "Delete for good" $SYNC_PAGE) $(S many "$WORK/deleted.raw" "Your first computer" $SYNC_PAGE) $(find "$WORK/srv/vaults" -type f | wc -l)" "1 1 0"
  check "the other one hears of it, and stops when told" "$(S many "$WORK/gone.raw" "Sync has stopped" $SYNC_PAGE) $(S many "$WORK/stopped.raw" "Your first computer" $SYNC_PAGE)" "1 1"
  check "nothing of it is left, and no bookmark is lost" "$(ls "$WORK"/data-[ab]/browser/ | grep -c '^sync') $(sync_titles a) $(sync_titles b)" "0 Both;Tab B;Work/Only A;Work/Only B; Both;Tab B;Work/Only A;Work/Only B;"
  check "no crash" "$(coredumpctl list -q --no-pager --since "@$KIT_START" 2>/dev/null | awk '$NF ~ /browser/' | wc -l)" 0
  echo "      in sync $(cat "$WORK/when-first") s after the start, and $(cat "$WORK/when-back") s after the server came back"
}
sync_history() {   # 230 old pages arrive; a new one within a minute; one is forgotten on both, then all, after a question
  sync_two || return
  Y join "$HERE" "$PASSWORD" "$WORK/data-a:Desk" "$WORK/data-b:Laptop"; Y seen "$(sync_file a)" 230
  sync_when came 30 "$(sync_file b)" "https://old229.example/"; sync_when page 80 "$(sync_file a)" "win.html?n=C"
  sync_when one 15 "$(sync_file b)" "!https://old7.example/"; sync_when all 15 "$(sync_file a)" "!https://old229.example/"
  sync_script look "ls '$WORK'/srv/vaults/*/ > '$WORK/parts'"
  go a a "until 15 win A loaded; do @/b-start; until 20 win B loaded; do @/came; do @/look; wait 3000; ctrl 20; wait 800; type $U/win.html?n=C; key 28; until 10 win C loaded; do @/page
    ; do @/to-a; wait 500; $OPEN_HISTORY; shot @/list.raw; move 1500 $HISTORY_FIND; click; type old7.example; wait 700; shot @/found.raw; move $HISTORY_X; click; do @/one
    ; do @/to-b; wait 500; $OPEN_HISTORY; shot @/there.raw; tap $SYNC_PAGE Clear all history; wait 600; shot @/ask.raw; tap $SYNC_PAGE Clear on all; do @/all; wait 500; shot @/clear.raw
    ; do @/to-a; wait 500; do @/b-end; ctrl 16; gone 4" "$U/win.html?n=A"
  sync_end
  check "history: 230 pages are on the other computer" "$(sync_soon came 15) $(S many "$WORK/there.raw" "Old page 1" $SYNC_PAGE)" "yes 1"
  check "they went over by the month" "$(grep -c '^history\.' "$WORK/parts" | sed 's/^[2-9]$/some/')" some
  check "a new page is there within a minute" "$(sync_soon page 70) $(S many "$WORK/list.raw" "Tab C" $SYNC_PAGE)" "yes 1"
  check "one forgotten here is forgotten there" "$(sync_soon one 9)" yes
  check "clear all: asks first, then it is so on both" "$(S many "$WORK/ask.raw" "Clear on all computers" $SYNC_PAGE) $(sync_soon all 9) $(S many "$WORK/clear.raw" "Nothing yet." $SYNC_PAGE)" "1 yes 1"
  check "nothing of it is left on the server, or could be read there" "$(cat "$WORK"/srv/vaults/*/history.* | wc -c | sed 's/^[0-9]\{1,4\}$/little/') $(grep -rlaE 'example|win.html' "$WORK/srv" | wc -l)" "little 0"
  check "bookmarks stay" "$(sync_titles a)" "Both;Work/Only A;Work/Only B;"
  check "no crash" "$(coredumpctl list -q --no-pager --since "@$KIT_START" 2>/dev/null | awk '$NF ~ /browser/' | wc -l)" 0
  echo "      230 pages took $(cat "$WORK/when-came") s, a new one $(cat "$WORK/when-page") s, forgetting one $(cat "$WORK/when-one") s, all $(cat "$WORK/when-all") s"
}
# The same while Chromium does not run: the browser asks the server by itself (ui/src/net.rs).
sync_alone() { local own='default_engine = "Gecko"\n'; sync_trouble; }
long="sync_pair sync_trouble sync_alone sync_history $long"; sync_jobs="sync_pair sync_trouble sync_alone sync_history"
[ "${BASH_SOURCE[0]}" = "$0" ] && { rm -rf "$WORK"/data-*; together ${@:-$sync_jobs}; echo "$fails failed, after $SECONDS s."; exit "$fails"; }
