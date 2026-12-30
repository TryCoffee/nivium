#!/bin/bash
# regress.sh, leave.sh, import.sh, settings.sh, side.sh, glass.sh, windows.sh, bookmarks.sh, transfer.sh, sync.sh, engines.sh, menus.sh, sleep.sh, shields.sh, parts.sh, stuck.sh and update.sh (with B_FAKE, a build with --features fake-updates) together, side by side; the typing test alone, afterwards.
# usage: [WORK=dir] [B=browser] [JOBS=n] all.sh [quick] ; quick: only regress.sh and leave.sh; see regress.sh. Exit code: how many failed.
d=$(dirname "$(realpath "$0")"); . "$d/regress.sh"; . "$d/leave.sh"; . "$d/import.sh"; . "$d/settings.sh"; . "$d/side.sh"; . "$d/glass.sh"; . "$d/windows.sh"; . "$d/bookmarks.sh"; . "$d/transfer.sh"; . "$d/sync.sh"; . "$d/engines.sh"; . "$d/menus.sh"; . "$d/sleep.sh"; . "$d/shields.sh"; . "$d/parts.sh"; . "$d/stuck.sh"; . "$d/update.sh"
# All in one shell: a helper of the same name in two of them, but not the same, breaks the first one's tests in silence.
# One of several lines counts as not the same.
twice=$(cd "$d" && grep -E '^[A-Za-z_]+\(\) ' regress.sh leave.sh import.sh settings.sh side.sh glass.sh windows.sh bookmarks.sh transfer.sh sync.sh engines.sh menus.sh sleep.sh shields.sh parts.sh stuck.sh update.sh | sed '/[^{]$/s/^[^:]*://' | sort -u | sed -E 's/^[^:( ]*\.sh://; s/\(.*//' | sort | uniq -d | xargs)
[ -z "$twice" ] || { echo "FAIL  defined differently in two scripts: $twice"; exit 1; }
rm -rf "$WORK"/data-*
[ "$1" != quick ] && [ ! -x "${B_FAKE:-}" ] && { echo "FAIL  update.sh cannot run: B_FAKE (a build with --features fake-updates) is not given"; fails=1; update_jobs=; }
if [ "$1" = quick ]; then import_jobs= settings_jobs= side_jobs= glass_jobs= windows_jobs= bookmarks_jobs= transfer_jobs= sync_jobs= engines_jobs= menus_jobs= sleep_jobs= shields_jobs= parts_jobs= stuck_jobs= update_jobs=; else regress_jobs="traffic $regress_jobs"; fi
together $regress_jobs $leave_jobs $import_jobs $settings_jobs $side_jobs $glass_jobs $windows_jobs $bookmarks_jobs $transfer_jobs $sync_jobs $engines_jobs $menus_jobs $sleep_jobs $shields_jobs $parts_jobs $stuck_jobs $update_jobs; [ "$1" = quick ] || together typing
no_crashes; regress_sheet; leave_sheet; [ "$1" = quick ] || { import_sheet; settings_sheet; side_sheet; glass_sheet; windows_sheet; bookmarks_sheet; engines_sheet; menus_sheet; sleep_sheet; [ -z "$update_jobs" ] || update_sheet; }; echo "$fails failed, after $SECONDS s."; exit "$fails"
