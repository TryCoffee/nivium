#!/bin/bash
# Bookmarks in folders, and the bookmarks bar. usage: [WORK=dir] [B=browser] [JOBS=n] bookmarks.sh. Exit code: how many failed.
. "$(dirname "$(realpath "${BASH_SOURCE[0]}")")/lib.sh"; . "$K/import.sh"
# Where things are (the coder's report, checked on screenshots). The bar: y 86-118, items centred at y 104 from x 8.
STAR="move 2447 65; click"; BAR="0 86 2500 32"; MORE="move 2539 104; click"
BOX="2240 85 320 175"   # the star's box: name field (2400,145), folders (2400,187), Remove (2440,226), Done (2515,226)
BELOW="0 118 1000 300"; RIGHT="240 70 2320 1370"; SCREEN="0 0 2560 1440"; BOXLIST="2240 85 320 300"
# Settings > Bookmarks: the search field, New folder, the list (OCR misses words in large boxes)
SEARCH="980 190 830 50"; NEWF="1600 120 300 60"; LIST="980 240 830 220"; ASK="700 80 1200 500"
MAKE="move 2517 228; click"   # the new folder field's button, in the star's box
TAB1="ctrl 2"; TAB2="ctrl 3"   # Ctrl+1, Ctrl+2
S() { python3 "$K/screen.py" "$@"; }
PLACES() { echo "$WORK/data-${1:-a}/browser/places.json"; }
marks() { python3 "$K/bookmarks.py" "$(PLACES)" "$@"; }    # "folder/title<TAB>url" for each bookmark; marks folders: the folders
make() { python3 "$K/bookmarks.py" "$(PLACES)" make "$1"; }
# bar SHOT [BOX]: the bar's words in small letters, without icons, spaces and dots (OCR glues some words); ns WORDS: the same for what is expected
bar() { S rows "$WORK/$1.raw" ${2:-$BAR} | tr ' ' '\n' | grep -E '[[:alpha:]]{2}|^[0-9]+$' | tr -d '\n.' | tr '[:upper:]' '[:lower:]'; }
ns() { echo "${1// /}" | tr '[:upper:]' '[:lower:]'; }
bar_set() { config bm "https_only = false\n${1:+bookmarks_bar = \"$1\"\n}"; }   # without a value: the default
toml() { grep -oE '^bookmarks_bar = "[A-Za-z]+"' "$WORK/cfg-bm/browser/settings.toml" | cut -d'"' -f2; }
W() { echo "$U/win.html?n=$1"; }
shown() { S near "$WORK/$1.raw" 1500 900 A:f4b6b6 B:b6e6b6 C:b6c6f4 D:f4e6a0; }   # which win.html page is in front (by its colour)
QUIT="ctrl 16; gone 8"; SETTINGS_BM="ctrl 38; wait 300; type browser://settings/bookmarks; key 28; wait 1500"
pages() { echo -n '{"folders":['"$1"'],"bookmarks":['; local f=$2 n; shift 2; for n in "$@"; do echo -n "[\"Page $n\",\"$U/win.html?n=$n\",$f],"; done | sed 's/,$//'; echo ']}'; }
bm_old() {   # places.json as it was, flat: all there, on the bar, and kept when written again
  marks old 3; bar_set Always
  go a bm "until 15 win A loaded; wait 1500; shot @/bar.raw; $STAR; wait 800; key 28; wait 500; $QUIT" "$(W A)"
  check "an old flat places.json still reads: on the bar" "$(bar bar)" "$(ns 'Bookmark 01 Bookmark 02 Bookmark 03')"
  check "and nothing is lost when it is written again" "$(marks | cut -f1 | tr '\n' ';')" "Bookmark 01;Bookmark 02;Bookmark 03;Tab A;"
}
bm_star() {   # the star and Ctrl+D: the box, its name, its folder (also a new one), Remove; Enter, and a click outside, keep it
  bar_set; local s="until 15 side Alpha loaded; wait 1000"
  go a bm "$s; $STAR; wait 900; shot @/added.raw; key 28; wait 600; $QUIT" "$U/side.html?n=Alpha"
  check "the star: Bookmark added, the bar, Remove (name and Done: white on blue, OCR cannot)" "$(for w in 'Bookmark added' 'Bookmarks bar' Remove; do S many "$WORK/added.raw" "$w" $BOX; done | tr '\n' ' ')" "1 1 1 "
  check "Enter keeps it, on the bar" "$(marks | grep -c "^Alpha	.*side.html?n=Alpha")" 1
  go a bm "$s; ctrl 32; wait 900; shot @/edit.raw; ctrl 30; type Kept page; wait 300; move 2400 187; click; wait 700; shot @/list.raw; tap $BOXLIST New folder...; wait 600; shot @/new.raw; type Fresh; wait 200; $MAKE; wait 600; move 1200 900; click; wait 800; $QUIT" "$U/side.html?n=Alpha"
  check "Ctrl+D on a kept page: Edit bookmark" "$(S many "$WORK/edit.raw" 'Edit bookmark' $BOX)" 1
  check "its folder list has New folder..." "$(S many "$WORK/list.raw" 'New folder...' $BOXLIST) $(S many "$WORK/new.raw" 'Name of the new folder' 2240 205 270 50)" "1 1"
  check "a new folder from the box; renamed; a click outside keeps it all" "$(marks | cut -f1)" "Fresh/Kept page"
  go a bm "$s; $STAR; wait 900; move 2440 226; click; wait 800; $QUIT" "$U/side.html?n=Alpha"
  check "Remove takes it back, the folder stays" "$(marks | grep -c side.html) $(marks folders)" "0 Fresh"
}
bm_shown() {   # Always, On new tabs (the default), Never; Ctrl+Shift+B
  marks old 3; local s="until 15 win A loaded; wait 1500; shot @/page.raw; ctrl 20; wait 1200; shot @/newtab.raw" all=bookmark01bookmark02bookmark03
  bar_set; go a bm "$s; $TAB1; wait 800; ctrlshift 48; wait 1200; shot @/keys.raw; ctrlshift 48; wait 1200; shot @/keys2.raw; $TAB2; wait 1000; shot @/keys3.raw; wait 500; $QUIT" "$(W A)"
  check "the default, On new tabs: not on a page, on a new tab" "'$(bar page)' '$(bar newtab)'" "'' '$all'"
  check "Ctrl+Shift+B: Always, again: Never (also on a new tab)" "'$(bar keys)' '$(bar keys2)' '$(bar keys3)' $(toml)" "'$all' '' '' Never"
  bar_set Always; go a bm "$s" "$(W A)"; check "Always: on a page and on a new tab" "$(bar page) | $(bar newtab)" "$all | $all"
  bar_set NewTabs; go a bm "until 15 win A loaded; wait 800; ctrl 20; wait 1500; shot @/newtab.raw; $TAB1; wait 1000; shot @/page.raw" "$(W A)"; check "On new tabs, set" "'$(bar page)' '$(bar newtab)'" "'' '$all'"
  bar_set Never; go a bm "$s" "$(W A)"; check "Never: on neither" "'$(bar page)' '$(bar newtab)'" "'' ''"
}
bm_open() {   # a click opens it here; a middle click, Ctrl+click and "Open in new tab" open behind
  make "$(pages '' 0 B C D E)"; bar_set Always
  go a bm "until 15 win A loaded; wait 1500; tap $BAR Page B; until 10 win B loaded; wait 800; mtap $BAR Page C; until 10 win C loaded; wait 800; ctap $BAR Page D; until 10 win D loaded; wait 800; rtap $BAR Page E; wait 700; shot @/menu.raw; tap $BELOW Open in new tab; until 10 win E loaded; wait 1500; shot @/tabs.raw" "$(W A)"
  check "a click on the bar opens it in the tab" "$(grep -c 'win A gone' "$WORK/log")" 1
  check "middle click, Ctrl+click, Open in new tab: new tabs, behind" "$(S tabs "$WORK/tabs.raw" | tr '|' '\n' | grep -c .) $(grep -cE 'win [CDE] loaded' "$WORK/log") $(shown tabs)" "4 3 B"
  check "a bookmark's menu" "$(for w in 'Open in new tab' Edit Delete; do S many "$WORK/menu.raw" "$w" $BELOW; done | tr '\n' ' ')" "1 1 1 "
}
bm_menus() {   # from the bar: Edit and Delete a bookmark; Rename and Delete a folder
  make "$(pages '[1,"Group",0],[2,"Empty one",0]' 0 B C)"; bar_set Always
  go a bm "until 15 win A loaded; wait 1500; rtap $BAR Page B; wait 700; tap $BELOW Edit; wait 800; shot @/edit.raw; ctrl 30; type Better; key 28; wait 800; rtap $BAR Group; wait 700; shot @/fmenu.raw; tap $BELOW Rename; wait 700; ctrl 30; type Crowd; key 28; wait 800; rtap $BAR Page C; wait 700; tap $BELOW Delete; wait 800; rtap $BAR Empty one; wait 700; tap $BELOW Delete; wait 800; shot @/after.raw; $QUIT" "$(W A)"
  check "Edit from the bar: the box, with its name" "$(( $(S many "$WORK/edit.raw" 'Edit bookmark' $BELOW) + $(S many "$WORK/edit.raw" 'Edit bookmark' $BOX) ))" 1
  check "a folder's menu" "$(for w in 'Open all in tabs' Rename Delete; do S many "$WORK/fmenu.raw" "$w" $BELOW; done | tr '\n' ' ')" "1 1 1 "
  check "renamed bookmark and folder; a bookmark and an empty folder deleted without a question" "$(marks | cut -f1 | tr '\n' ';') $(marks folders | tr '\n' ';') $(bar after)" "Better; Crowd; crowdbetter"
}
bm_open_all() {   # Open all in tabs: at once for a few; a question for more than 15
  python3 - "$(PLACES)" "$U" <<'PY'
import json,os,sys
p,u=sys.argv[1:]; d=json.load(open(p)) if os.path.exists(p) else {'history':[]}
d['folders']=[{'id':1,'name':'Three','parent':0,'place':0},{'id':2,'name':'Sixteen','parent':0,'place':1}]
d['bookmarks']=[{'url':f'{u}/win.html?n=T{i}','title':f'T{i}','added':1,'folder':1,'place':i} for i in range(3)]+[{'url':f'{u}/win.html?n=S{i}','title':f'S{i}','added':1,'folder':2,'place':i} for i in range(16)]
json.dump(d,open(p,'w'))
PY
  bar_set Always
  go a bm "until 15 win A loaded; wait 1500; rtap $BAR Three; wait 700; tap $BELOW Open all in tabs; until 10 3x win T. loaded; wait 800; $(mark many); rtap $BAR Sixteen; wait 700; tap $BELOW Open all in tabs; wait 1000; shot @/ask.raw; tap $BELOW Cancel; wait 1500; $(mark open); rtap $BAR Sixteen; wait 700; tap $BELOW Open all in tabs; wait 1000; tap $BELOW Cancel +68; until 20 16x win S[0-9]+ loaded; wait 1000" "$(W A)"
  check "Open all in tabs: three tabs, no question" "$(grep -c 'win T. loaded' "$WORK/log")" 3
  check "sixteen: asked first" "$(S many "$WORK/ask.raw" 'Open 16 tabs?' $BELOW) $(between many open | grep -c 'loaded')" "1 0"
  check "Open: sixteen tabs" "$(between open end | grep -cE 'win S[0-9]+ loaded')" 16
}
bm_import() {   # the fake Brave: its folders kept; the bar shows its bar; a folder opens as a list below it, a subfolder in that
  brave; keys key; config i "https_only = false\nbookmarks_bar = \"Always\"\n"
  BEFORE=$WORK/key go a i "$SETTINGS; move 1700 437; click; wait 6000; shot @/imported.raw; ctrl 16; gone 8" $U/cookie.html   # the bar moves the page down
  check "imported with their folders" "$(marks | grep -E 'one|two|three|four|ours' | cut -f1 | tr '\n' ';')" "One;Mobile bookmarks/Four;Other bookmarks/Theirs;Work/Two;Work/Inner/Three żółć;"
  go a i "until 15 cookie; wait 1500; shot @/bar.raw; tap $BAR Work; wait 800; shot @/work.raw; tap $BELOW Inner; wait 800; shot @/inner.raw" $U/cookie.html
  check "the bar: what it had on its bar, and its other folders" "$(bar bar)" "$(ns 'One Work Other bookmarks Mobile bookmarks')"
  check "a folder opens as a list below it" "$(S rows "$WORK/work.raw" $BELOW | tr '|' '\n' | grep -E 'Two|Inner' | tr '\n' ';')" "Two;Inner;"
  check "a folder in it: a line back first, then what it holds" "$(S many "$WORK/inner.raw" Work 0 126 300 30) $(S many "$WORK/inner.raw" Three 0 157 300 30) $(S many "$WORK/inner.raw" Two $BELOW)" "1 1 0"
}
bm_moved() {   # an old, flat import, then one with folders: they move into their folders, and that is said
  brave; keys key; make '{"bookmarks":[["One","https://one.example/",0],["Two","https://two.example/",0],["Three żółć","https://three.example/ż",0],["Four","http://four.example/",0]]}'
  BEFORE=$WORK/key go a i "$SETTINGS; $IMPORT; wait 5000; shot @/i.raw; ctrl 16; gone 8" $U/cookie.html
  check "a second import moves them into their folders, and says so" "$(says i | grep -oE '[0-9]+ bookmarks? (were|was) moved into')" "3 bookmarks were moved into"
  check "each once, where it belongs" "$(marks | grep -E 'one|two|three|four' | cut -f1 | tr '\n' ';')" "One;Mobile bookmarks/Four;Work/Two;Work/Inner/Three żółć;"
}
bm_side() {   # with slim side tabs there is no tab strip: the bar is higher up
  marks old 3; config bm 'https_only = false\nbookmarks_bar = "Always"\nside_tabs = true\nside_slim = true\n'
  go a bm "until 15 win A loaded; wait 1500; shot @/bar.raw; wait 100" "$(W A)"
  check "with slim side tabs: the bar under the toolbar" "$(bar bar '0 46 2500 32')" "$(ns 'Bookmark 01 Bookmark 02 Bookmark 03')"
}
bm_many() {   # more than fit: », with the rest
  marks old 60; bar_set Always
  go a bm "until 15 win A loaded; wait 1500; shot @/bar.raw; $MORE; wait 900; shot @/more.raw; move 2300 600; scroll 20; wait 300; scroll 20; wait 300; scroll 20; wait 800; shot @/end.raw" "$(W A)"
  local last list="1700 118 860 900"; last=$(bar bar | grep -oE '[0-9]+$')
  check "more than fit: » lists from the next one on, and scrolls to the last" "$(S many "$WORK/more.raw" "Bookmark $(printf %02d $((10#${last:-0} + 1)))" $list) $(S many "$WORK/more.raw" "Bookmark ${last:-x}" $list) $(S many "$WORK/end.raw" 'Bookmark 60' $list)" "1 0 1"
}
bm_settings() {   # Settings > Bookmarks: folders closed at first; search shows the folder; New folder, Rename, Move to, Delete
  make "$(pages '[1,"Kept",0]' 1 Inside) " ; python3 - "$(PLACES)" <<'PY'
import json,sys
p=sys.argv[1]; d=json.load(open(p)); d['bookmarks']+=[{'url':f'https://b0{i}.example/','title':f'Bookmark 0{i}','added':1,'folder':0,'place':i} for i in (1,2)]; json.dump(d,open(p,'w'))
PY
  bar_set; local s="until 15 win A loaded; wait 800; $SETTINGS_BM"
  go a bm "$s; shot @/tree.raw; tap $SEARCH Search bookmarks; type Inside; wait 1000; shot @/found.raw; $QUIT" "$(W A)"
  go a bm "$s; tap $LIST Kept; wait 800; shot @/opened.raw" "$(W A)"
  check "folders closed at first; a click opens one" "$(S many "$WORK/tree.raw" Kept $LIST) $(S many "$WORK/tree.raw" 'Page Inside' 980 284 830 32) $(S many "$WORK/opened.raw" 'Page Inside' 980 284 830 32)" "1 0 1"
  check "a search shows the folder of what it finds" "$(S many "$WORK/found.raw" 'Page Inside' 980 252 830 38) $(S many "$WORK/found.raw" Kept 1460 252 120 38)" "1 1"
  go a bm "$s; tap $NEWF New folder; wait 700; shot @/newfolder.raw; type Fresh; key 28; wait 800; shot @/made.raw; tap $LIST Rename|Kept; wait 700; ctrl 30; type Saved; key 28; wait 800; tap $LIST Move to|Bookmark 01; wait 700; shot @/moveto.raw; tap $LIST >Saved; wait 800; shot @/moved.raw; $QUIT" "$(W A)"
  check "New folder, Rename, Move to" "$(marks folders | sort | tr '\n' ';') $(marks | cut -f1 | tr '\n' ';')" "Fresh;Saved; Bookmark 02;Saved/Page Inside;Saved/Bookmark 01;"
  go a bm "$s; tap $LIST Delete|Saved; wait 800; shot @/ask.raw; tap $ASK Cancel +70; wait 800; shot @/one.raw; move 1766 296; click; wait 800; shot @/gone.raw; $QUIT" "$(W A)"
  check "deleting a folder asks, with what is in it" "$(S many "$WORK/ask.raw" 'Delete the folder' $ASK) $(S text "$WORK/ask.raw" $ASK | grep -oE 'and the [0-9]+ bookmarks in it')" "1 and the 2 bookmarks in it"
  check "deleted with what it held; an empty one without a question" "$(marks folders | wc -l) $(marks | cut -f1 | tr '\n' ';')" "0 Bookmark 02;"
}
bm_switch() {   # the bar on new tabs only: switching tabs resizes the page at most once
  marks old 3; bar_set
  go a bm "until 15 win A loaded; wait 1000; ctrl 20; wait 1200; $(mark back); $TAB1; wait 1500; $(mark again); $TAB2; wait 1200; $TAB1; wait 1500; $(mark end)" "$(W A)"
  local one two; one=$(between back again | grep -c 'win A height'); two=$(between again end | grep -c 'win A height')
  check "switching to the page from a new tab with the bar: resized at most once, each time" "$([ "$one" -le 1 ] && [ "$two" -le 1 ] && echo yes || echo "$one and $two times")" yes
}
long="bm_import bm_moved bm_settings bm_star bm_shown $long"; bookmarks_jobs="bm_old bm_star bm_shown bm_open bm_menus bm_open_all bm_import bm_moved bm_many bm_side bm_settings bm_switch"
bookmarks_sheet() { sheet 1100 bm_star/added bm_star/list bm_open/menu bm_menus/fmenu bm_open_all/ask bm_import/work bm_import/inner bm_many/more bm_settings/found bm_settings/ask; mv "$WORK/sheet.png" "$WORK/bookmarks.png"; echo "Look at $WORK/bookmarks.png: Bookmark added; folder list; bookmark menu; folder menu; Open 16 tabs?; folder; subfolder; »; search; delete question."; }
[ "${BASH_SOURCE[0]}" = "$0" ] || return 0
together $bookmarks_jobs; bookmarks_sheet; echo "$fails failed."; exit "$fails"
