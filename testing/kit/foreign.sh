#!/bin/bash
# Cookies and storage of sites embedded in a page, on the second visit. usage: [WORK=dir] [B=browser] foreign.sh ENGINE
. "$(dirname "$(realpath "$0")")/lib.sh"; serve; trap unserve EXIT; e=${1:-Servo}
config one "default_engine = \"$e\"\n"; config two "default_engine = \"$e\"\ntrackers_allowed = [\"sub.news.localhost\"]\n"
for c in one two; do rm -rf "$WORK/data-3"; mkdir -p "$WORK/data-3/browser"; [ -d "$WORK/filters" ] && cp -r "$WORK/filters" "$WORK/data-3/browser/"
  go 3 $c "wait 7000; ctrl 16; wait 4000" $U/third.html; go 3 $c "wait 7000; ctrl 16; wait 4000" $U/third.html
  echo "== $e, $([ $c = one ] && echo blocking || echo 'with an exception for the site')"; sort -u "$WORK/log" | grep -v 'third-party .*=$'; done
# A frame of the page's own site keeps them: at first, coming from another site, and going back.
echo "== $e, frames of the site itself"
go 3 one "wait 6000; ctrl 38; wait 300; type http://shop.localhost:$PORT/third.html; key 28; wait 5000; ctrl 38; wait 300; type $U/ownframe.html?2; key 28; wait 5000; alt 105; wait 3000; alt 105; wait 5000" $U/ownframe.html
grep -E 'own site frame|ownframe|third-party cookie' "$WORK/log"
