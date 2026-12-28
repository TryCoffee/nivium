#!/bin/bash
# The very first start: no filter lists yet. The first page must be blocked as every later one. usage: [B=browser] first.sh [ENGINE...]
# (Fetches the lists from their servers, once per engine: not for running all the time.)
# A short path: Ladybird's socket lies in it.
export WORK=${XDG_RUNTIME_DIR:-/tmp}/nq-$$; . "$(dirname "$(realpath "$0")")/lib.sh"; serve; trap 'unserve; rm -rf "${WORK:?}"' EXIT
for e in ${@:-Chromium Gecko Ladybird}; do
  config "first$e" "default_engine = \"$e\"\n"; rm -rf "$WORK/data-f$e"
  go "f$e" "first$e" "until 25 7x =(blocked|LOADED)$; wait 1500; ctrl 16; wait 1500" $U/trackers.html
  check "$e: trackers blocked on the first page of all" "$(count '^(tracker (script|image|fetch|in a frame)|ad script)=blocked')" 5
  check "$e: other scripts load" "$(has 'own script=LOADED')" yes
done
# The lists cannot be had: pages load all the same, and soon.
for e in $([ $# = 0 ] && echo Gecko); do
  config offline "default_engine = \"$e\"\n"; rm -rf "$WORK/data-fo"
  HTTPS_PROXY=http://127.0.0.1:1 go fo offline "until 25 1x own script=LOADED; wait 300; ctrl 16; wait 1500" $U/trackers.html
  check "$e: without the lists pages load" "$(has 'own script=LOADED')" yes
done
echo "$fails failed."
