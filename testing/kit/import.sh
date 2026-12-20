#!/bin/bash
# Importing from another browser: a made-up Brave profile (otherbrowser.py) whose browser is "running", its key in
# the private keyring. usage: [WORK=dir] [B=browser] [JOBS=n] import.sh. Exit code: how many failed.
. "$(dirname "$(realpath "${BASH_SOURCE[0]}")")/lib.sh"
# Settings as they open (General): the line of the other browser, found by its name; its Import button, the text under it.
LINE="1000 100 800 1000"; IMPORT="tap $LINE Import|Brave Origin Nightly; wait 2500"; SETTINGS="until 15 cookie; wait 1000; ctrl 51; wait 2000"
brave() {   # [whole]: the profile and a config for it; "$F" is its folder
  config i 'https_only = false\n'; F="$WORK/cfg-i/BraveSoftware/Brave-Origin-Nightly/Default"; mkdir -p "${F%/*}"
  python3 "$K/otherbrowser.py" make "$F" "$PORT" $1 & other=$!; trap 'kill $other; unserve' EXIT
  for _ in $(seq 100); do [ -f "$F.ready" ] && break; sleep .1; done
  keys key
  # What the browser leaves in its runtime folder; and one more visit in the other browser.
  echo 'ls "$XDG_RUNTIME_DIR" >> "$WORK/runtime"; ls "$XDG_RUNTIME_DIR" | grep import >> "$WORK/copies"; true' > "$WORK/copied"
  echo "touch '$F.more'; for _ in \$(seq 50); do [ -f '$F.more' ] || break; sleep .1; done; sleep .5" > "$WORK/more"
}
# keys [key | key wrong] [wallet [refuse]]: what runs on the private bus before the browser: puts the key into the keyring,
# starts KWallet. $WORK/asked: who asks the keyring for it, $WORK/wallet what KWallet is asked.
keys() {
  local how="$*"; { echo '#!/bin/bash'; [ "$1" != key ] || echo "python3 '$K/otherbrowser.py' ${how%%wallet*}"
    echo "stdbuf -oL dbus-monitor --session \"type='method_call',interface='org.freedesktop.Secret.Collection',member='SearchItems'\" > '$WORK/asked' 2>&1 &"
    [[ "$how" != *wallet* ]] || echo "rm -f '$WORK/wallet'; python3 '$K/wallet.py' '$WORK/wallet' ${how##*wallet} > '$WORK/wallet.out' 2>&1 & for _ in \$(seq 50); do grep -q here '$WORK/wallet' && break; sleep .1; done"
    echo 'sleep .3'; } > "$WORK/key"; chmod +x "$WORK/key"
}
asked() { grep -c '"brave"' "$WORK/asked"; }
sums() { (cd "$F" && sha256sum ./* && ls -A); }
# says SHOT: the words on the import line's hint (needs tesseract, with English or Polish).
says() {
  local y; y=$(python3 "$K/screen.py" find "$WORK/$1.raw" "Brave Origin Nightly" $LINE | cut -d' ' -f2); [ -n "$y" ] || return
  python3 - "$WORK/$1.raw" "$WORK/$1.png" 1040 $((y + 9)) 610 45 <<'PY'
import sys
from PIL import Image
x,y,w,h=map(int,sys.argv[3:]); im=Image.frombytes('RGB',(2560,1440),open(sys.argv[1],'rb').read()).crop((x,y,x+w,y+h)).convert('L'); im.resize((im.width*3,im.height*3),Image.BICUBIC).save(sys.argv[2])
PY
  tesseract "$WORK/$1.png" - --psm 6 -l "$(tesseract --list-langs | grep -xm1 -e eng -e pol)" 2>/dev/null | tr '\n' ' ' | sed 's/  */ /g; s/ $//'
}
# places PYTHON: evaluates this with b (our bookmarks by address) and h (our history by address), without the test's own pages.
places() {
  python3 - "$WORK/data-a/browser/places.json" "$1" <<'PY'
import json,sys
d=json.load(open(sys.argv[1])); here=lambda l:{x['url']:x for x in l if 'localhost' not in x['url']}
b,h=here(d['bookmarks']),here(d['history']); T=1767225600
print(eval(sys.argv[2]))
PY
}
import_all() {
  local first before once key="$WORK/key" fill script site; brave
  # Ours: a login that the other browser has, too, a bookmark and two pages.
  go a i "served 15 /login.html; wait 2500; move 260 160; click; wait 300; type me@test.pl; move 260 210; click; wait 300; type ours; key 28; wait 2500; move 352 219; click; wait 1500; ctrl 16; gone 8" http://shop.localhost:$PORT/login.html
  python3 - "$WORK/data-a/browser/places.json" <<'PY'
import json,sys
d=json.load(open(sys.argv[1])); T=1767225600
d['bookmarks']=[{'url':'https://ours.example/','title':'Ours','added':5}]
d['history']+=[{'url':'https://old.example/','title':'Ours, earlier','visits':3,'last':T-10**6},{'url':'https://new.example/','title':'Ours, later','visits':4,'last':T+10**6}]
json.dump(d,open(sys.argv[1],'w'))
PY
  before=$(sums)
  BEFORE=$key go a i "$SETTINGS; shot @/i1.raw; $IMPORT; shot @/i2.raw; do @/copied; ctrl 16; gone 8" $U/cookie.html
  check "what there is to import" "$(says i1)" "5 bookmarks, 1,203 pages of history, 5 passwords"
  check "the keyring was asked for the key" "$(asked)" 1
  check "what came" "$(says i2)" "Imported 4 bookmarks, 1,203 pages of history, 3 passwords. 1 bookmark was moved into its folder. 1 password was already here. 1 password could not be read."
  check "bookmarks from all folders, ours stays" "$(places '[(u[8:] if u[4]=="s" else u, x["title"]) for u,x in b.items()]')" "[('ours.example/', 'Ours'), ('one.example/', 'One'), ('two.example/', 'Two'), ('three.example/ż', 'Three żółć'), ('http://four.example/', 'Four')]"
  check "same page: visits added, the later date" "$(places '[(h[u]["visits"],h[u]["last"]-T) for u in ("https://old.example/","https://new.example/")]')" "[(8, 0), (6, 1000000)]"
  check "pages the other browser had not yet written to its file" "$(places 'h["https://late.example/"]["visits"]')" 3
  check "all pages, no hidden ones" "$(places 'len(h), "https://frame.example/" in h, any("chrome:" in u for u in h)')" "(1203, False, False)"
  check "the other browser's files untouched" "$(sums)" "$before"
  check "no copies left" "$(wc -l < "$WORK/copies") $(grep -c . "$WORK/runtime" | sed 's/^[1-9].*/looked/')" "0 looked"; check "passwords sealed" "$(grep -acE 'ten and old|only in the log|eleven' "$WORK/data-a/browser/passwords")" 0
  # The passwords, on pages that ask for them, after a restart. ours: not theirs.
  fill="wait 2500; move 260 160; click; wait 1200; move 300 225; click; wait 800; key 28; wait 2000"; script="served 15 /login.html; $fill"
  for site in ten late shop; do script+="; ctrl 38; wait 300; type http://$site.localhost:$PORT/login.html; key 28; wait 1500; $fill"; done
  go a i "$script; shot @/i3.raw" http://eleven.localhost:$PORT/login.html
  check "imported passwords filled" "$(grep -a 'form sent' "$WORK/log" | cut -c11- | tr '\n' ';')" "me@eleven.pl / zażółć 11!;me@ten.pl / ten and old;me@late.pl / only in the log;me@test.pl / ours;"
  # Again, after the restart: nothing new. Then one more visit there.
  first=$(places 'b, h'); before=$(sums)
  go a i "$SETTINGS; $IMPORT; shot @/i4.raw; ctrl 16; gone 8" $U/cookie.html; check "a second time: nothing new" "$(says i4)" "Nothing new to import. 4 passwords were already here. 1 password could not be read."
  check "and nothing changed" "$([ "$(places 'b, h')" = "$first" ] && echo same)" same; check "files untouched the second time" "$(sums)" "$before"
  once=$(places '{**h, "https://old.example/": 0}')
  go a i "$SETTINGS; do @/more; $IMPORT; shot @/i5.raw; ctrl 16; gone 8" $U/cookie.html
  check "one new visit there: one more here" "$(says i5) $(places 'h["https://old.example/"]["visits"], h["https://old.example/"]["last"]-T')" "Imported 1 page of history. 4 passwords were already here. 1 password could not be read. (9, 2000)"
  check "nothing else changed" "$([ "$(places '{**h, "https://old.example/": 0}')" = "$once" ] && echo same)" same
}
import_no_key() {   # the keyring does not have the other browser's key
  brave; keys; BEFORE=$WORK/key go a i "$SETTINGS; $IMPORT; shot @/i6.raw; ctrl 16; gone 8" $U/cookie.html
  check "no key: the rest comes, and why" "$(says i6)" "Imported 5 bookmarks, 1,203 pages of history, 1 password. Passwords could not be read: your desktop's keyring does not have their key."
  check "no key: bookmarks and history are here" "$(places 'len(b), len(h)')" "(5, 1203)"
}
wallet_line="Imported 5 bookmarks, 1,203 pages of history, 4 passwords. 1 password could not be read."
import_wallet() {   # the key in KWallet; the keyring has one of the same name that does not fit
  brave whole; keys key wrong wallet; BEFORE=$WORK/key go a i "$SETTINGS; $IMPORT; shot @/i8.raw; ctrl 16; gone 8" $U/cookie.html
  check "key in KWallet, a wrong one in the keyring" "$(says i8)" "Imported 5 bookmarks, 1,203 pages of history, 4 passwords."; check "the keyring was not asked for it" "$(asked)" 0
  check "KWallet was opened and closed" "$(grep -c '^open .*-> 7' "$WORK/wallet") $(grep -c '^close 7' "$WORK/wallet")" "1 1"
}
import_wallet_refuses() {   # KWallet stays closed, the keyring has the key
  brave; keys key wallet refuse; BEFORE=$WORK/key go a i "$SETTINGS; $IMPORT; shot @/i9.raw; ctrl 16; gone 8" $U/cookie.html
  check "KWallet does not open, the key in the keyring" "$(says i9)" "$wallet_line"; check "KWallet was asked first" "$(grep -c '^open .*-> -1' "$WORK/wallet") $(asked)" "1 1"
}
import_ours() {   # a bookmark in a folder of ours stays there, even if the other browser has it in another folder
  brave; keys key
  python3 "$K/bookmarks.py" "$WORK/data-a/browser/places.json" make '{"folders":[[1,"Mine",0]],"bookmarks":[["Two of ours","https://two.example/",1]]}'
  BEFORE=$WORK/key go a i "$SETTINGS; $IMPORT; wait 3000; shot @/ours.raw; ctrl 16; gone 8" $U/cookie.html
  check "a bookmark in one of our folders stays where it is, with its name" "$(python3 "$K/bookmarks.py" "$WORK/data-a/browser/places.json" | grep -F two.example | cut -f1)" "Mine/Two of ours"
  check "and is not counted as moved" "$(says ours | grep -c 'moved into')" 0
}
import_damaged() {   # files that make no sense
  brave; kill "$other"; trap unserve EXIT; echo '{' > "$F/Bookmarks"; sleep .3; rm "$F"/History-wal; head -c 50000 /dev/urandom > "$F/History"; local before; before=$(sums)
  BEFORE=$WORK/key go a i "$SETTINGS; $IMPORT; shot @/i7.raw; do @/copied; ctrl 16; gone 8" $U/cookie.html
  check "damaged files: the passwords come" "$(says i7)" "Imported 4 passwords. Bookmarks could not be read. History could not be read. 1 password could not be read."
  check "damaged files: untouched, no copies left" "$(sums | cmp - <(echo "$before") && echo same) $(wc -l < "$WORK/copies")" "same 0"
}
long="import_all $long"; import_jobs="import_all import_ours import_no_key import_wallet import_wallet_refuses import_damaged"
import_sheet() { sheet 1100 import_all/i1 import_all/i2 import_all/i3 import_all/i4 import_all/i5 import_no_key/i6 import_damaged/i7 import_wallet/i8 import_wallet_refuses/i9; mv "$WORK/sheet.png" "$WORK/import.png"; echo "Look at $WORK/import.png: what there is; what came; our login on shop.localhost; nothing new; one page; no key; damaged files; KWallet; KWallet closed."; }
[ "${BASH_SOURCE[0]}" = "$0" ] || return 0
together $import_jobs; import_sheet; echo "$fails failed."; exit "$fails"
