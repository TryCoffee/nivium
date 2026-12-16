#!/bin/bash
# regress.sh, leave.sh and import.sh together, side by side; the typing test alone, afterwards.
# usage: [WORK=dir] [B=browser] [JOBS=n] all.sh [quick] ; quick: without import.sh, and see regress.sh. Exit code: how many failed.
d=$(dirname "$(realpath "$0")"); . "$d/regress.sh"; . "$d/leave.sh"; . "$d/import.sh"
rm -rf "$WORK"/data-*
if [ "$1" = quick ]; then import_jobs=; else regress_jobs="traffic $regress_jobs"; fi
together $regress_jobs $leave_jobs $import_jobs; [ "$1" = quick ] || together typing
no_crashes; regress_sheet; leave_sheet; [ "$1" = quick ] || import_sheet; echo "$fails failed, after $SECONDS s."; exit "$fails"
