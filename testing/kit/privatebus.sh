#!/bin/bash
# A private session bus with its own keyring (in $XDG_DATA_HOME/keyrings): tests never touch the real
# one. Everything on that bus (keyring, portals) is stopped when the program ends, also when the test
# stops it from outside. The program takes this script's place, so the bench knows its window.
# BEFORE: a script to run first, on the same bus. PIDFILE: gets the program's process number.
if [ "$1" = --after ]; then   # the part that stays: waits for the program to end, then cleans up
  while kill -0 "$2" 2>/dev/null; do sleep .05; done
  # AWAIT: a file that something the program leaves behind is to write first (AWAIT_S seconds at most, 5).
  [ -z "$AWAIT" ] || for _ in $(seq $((${AWAIT_S:-5} * 20))); do [ -e "$AWAIT" ] && break; sleep .05; done
  for e in /proc/[0-9]*/environ; do
    p=${e#/proc/}; p=${p%/environ}
    [ "$p" = "$$" ] && continue
    tr '\0' '\n' 2>/dev/null < "$e" | grep -qxE "DBUS_(SESSION_BUS|STARTER)_ADDRESS=$DBUS_SESSION_BUS_ADDRESS" && kill "$p"
  done 2>/dev/null
  kill "$3" 2>/dev/null; exit
fi
# Programs that this bus may start by itself: all but KWallet, so that nobody wakes the real one (import.sh brings its own).
d=$XDG_DATA_HOME/dbus-1/kit; rm -rf "$d"; mkdir -p "$d/services"; for f in /usr/share/dbus-1/services/*; do case $f in *kwallet*|*org.kde.secret*) ;; *) ln -s "$f" "$d/services/";; esac; done
sed "s#<standard_session_servicedirs */>#<servicedir>$d/services</servicedir>#" /usr/share/dbus-1/session.conf > "$d/bus.conf"
{ read -r DBUS_SESSION_BUS_ADDRESS; read -r bus; } < <(dbus-daemon --config-file="$d/bus.conf" --fork --print-address=1 --print-pid=1)
export DBUS_SESSION_BUS_ADDRESS; [ -n "$bus" ] || { echo "no private bus"; exit 1; }
setsid -f "$0" --after $$ "$bus" > /dev/null 2>&1 < /dev/null
printf test | gnome-keyring-daemon --unlock --components=secrets >/dev/null 2>&1
[ -z "$BEFORE" ] || "$BEFORE"
[ -z "$PIDFILE" ] || { echo $$ > "$PIDFILE"; echo "$XDG_RUNTIME_DIR" > "$PIDFILE.desktop"; }
exec "$@"
