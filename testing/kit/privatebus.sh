#!/bin/bash
# A private session bus with its own keyring (in $XDG_DATA_HOME/keyrings): tests never touch the real
# one. Everything on that bus (keyring, portals) is stopped when the program ends, also when the test
# stops this script from outside.
[ -n "$PRIVATE_BUS" ] || exec env PRIVATE_BUS=1 dbus-run-session -- "$0" "$@"
bus=$(for c in /proc/[0-9]*/stat; do read -r p _ _ pp _ < "$c" 2>/dev/null && [ "$pp" = "$PPID" ] && [ "$(cat /proc/$p/comm 2>/dev/null)" = dbus-daemon ] && echo "$p"; done 2>/dev/null)
cleanup() {
  for e in /proc/[0-9]*/environ; do
    p=${e#/proc/}; p=${p%/environ}
    [ "$p" = "$$" ] && continue
    tr '\0' '\n' 2>/dev/null < "$e" | grep -qE "^DBUS_(SESSION_BUS|STARTER)_ADDRESS=$DBUS_SESSION_BUS_ADDRESS\$" && kill "$p"
  done 2>/dev/null
  [ -n "$bus" ] && kill $bus 2>/dev/null
}
trap 'cleanup; exit 143' TERM INT HUP
printf test | gnome-keyring-daemon --unlock --components=secrets >/dev/null 2>&1
"$@" & child=$!
wait $child; code=$?
cleanup
exit $code
