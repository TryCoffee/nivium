#!/bin/bash
# Starts (or, after a stop or reboot, continues) the CEF build in the background at the lowest
# priority. usage: start.sh [all|fetch|compile|fetch-mac|compile-mac|fetch-win|compile-win]
# JOBS=18: so many compilers at once, not one for every thread; 36 of them take about 18 GB of memory.
# Look: tail -f progress.log compile.log   Stop: systemctl --user stop cef-build   Pause: ... kill -s STOP / CONT
set -e
here=$(dirname "$(realpath "$0")"); export CEF_BUILD=${CEF_BUILD:-$(realpath "$here/../../../cef-build")}; cd "$CEF_BUILD"
systemctl --user reset-failed cef-build 2>/dev/null || true
exec systemd-run --user --unit=cef-build --collect --working-directory="$PWD" \
  -p Nice=19 -p CPUWeight=1 -p IOWeight=1 -p IOSchedulingClass=idle -p OOMScoreAdjust=900 \
  -p KillSignal=SIGINT -p TimeoutStopSec=90 -E CEF_BUILD="$CEF_BUILD" -E JOBS="${JOBS:-}" "$here/build.sh" "${1:-compile}"
