#!/bin/bash
# What a fingerprinting script sees: a site twice in one run, after a restart, another site, and without
# the protection. usage: [WORK=dir] [B=browser] [ENGINE=Servo|Gecko|Ladybird] fingerprint.sh
. "$(dirname "$(realpath "$0")")/lib.sh"; serve; trap unserve EXIT
E=$(tr A-Z a-z <<< "${ENGINE:-plain}"); [ "$E" = chromium ] && E=plain; [ "$E" = ladybird ] && E=lady; d="default_engine = \"${ENGINE:-Chromium}\"\n"
config bare "${d}resist_fingerprinting = false\n"; config excepted "${d}fingerprinting_allowed = [\"sub.news.localhost\"]\n"
other=http://shop.localhost:$PORT
one() { go f "$2" "$3" "$4"; python3 -c "
import sys
for l in open(sys.argv[1]):
    if l.startswith('fp '): print(l[l.index('fp ')+3:].rstrip())" "$WORK/log" > "$WORK/fp-$1.txt"; }
rm -rf "$WORK/data-f"; go f $E "wait 4000" $U/ok.js
one first $E "until 25 ^fp done; shot @/fp.raw" $U/fp.html
one again $E "until 25 ^fp done; ctrl 38; wait 300; type $U/fp.html?2; key 28; until 25 2x ^fp done; wait 300" $U/fp.html
one other $E "until 25 ^fp done; wait 300" $other/fp.html
one excepted excepted "until 25 ^fp done; wait 300" $U/fp.html
one bare bare "until 25 ^fp done; wait 300" $U/fp.html
one bare2 bare "until 25 ^fp done; wait 300" $other/fp.html
python3 - "$WORK" <<'PY'
import sys
W=sys.argv[1]; runs=('first','again','other','excepted','bare','bare2'); d={}
for r in runs:
    d[r]=[l.split('=',1) for l in open(f'{W}/fp-{r}.txt').read().split('\n') if '=' in l]
first=dict(d['first']); twice=[dict(d['again'][:len(first)]),dict(d['again'][len(first):])]; get=lambda r,k:dict(d[r]).get(k,'-')
print(f"{'':18}{'same run':10}{'restart':10}{'other site':12}{'excepted':10}without protection")
for k in first:
    s=lambda a,b:'same' if a==b else 'differs'
    print(f"{k:18}{s(twice[0].get(k),twice[1].get(k)):10}{s(first[k],twice[0].get(k)):10}{s(first[k],get('other',k)):12}{s(get('excepted',k),get('bare',k)) :10}{s(first[k],get('bare',k))}")
print()
for k in ('canvas again','frame','white stays','opaque stays','single pixel','gpu','webgpu','threads','memory','fonts','fonts.check','local()','sound','measureText','rects','box','worker','shared worker','speed','agent','rest'): print(f"{k}\n    with    {first.get(k)}\n    without {get('bare',k)}")
PY
