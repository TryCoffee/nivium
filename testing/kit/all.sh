#!/bin/bash
# regress.sh, leave.sh, import.sh, settings.sh, side.sh, windows.sh, bookmarks.sh and transfer.sh together, side by side; the typing test alone, afterwards.
# usage: [WORK=dir] [B=browser] [JOBS=n] all.sh [quick] ; quick: only regress.sh and leave.sh; see regress.sh. Exit code: how many failed.
d=$(dirname "$(realpath "$0")"); . "$d/regress.sh"; . "$d/leave.sh"; . "$d/import.sh"; . "$d/settings.sh"; . "$d/side.sh"; . "$d/windows.sh"; . "$d/bookmarks.sh"; . "$d/transfer.sh"
rm -rf "$WORK"/data-*
if [ "$1" = quick ]; then import_jobs= settings_jobs= side_jobs= windows_jobs= bookmarks_jobs= transfer_jobs=; else regress_jobs="traffic $regress_jobs"; fi
together $regress_jobs $leave_jobs $import_jobs $settings_jobs $side_jobs $windows_jobs $bookmarks_jobs $transfer_jobs; [ "$1" = quick ] || together typing
no_crashes; regress_sheet; leave_sheet; [ "$1" = quick ] || { import_sheet; settings_sheet; side_sheet; windows_sheet; bookmarks_sheet; }; echo "$fails failed, after $SECONDS s."; exit "$fails"
