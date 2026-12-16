#!/bin/bash
# Films the interface: eight shots in quick succession, as one picture ($WORK/film.png).
# usage: [WORK=dir] [B=browser] film.sh "commands before; the last starts the movement" PAUSE_MS X,Y,X2,Y2 [SETTINGS] [ARGS...]
# e.g. film.sh "wait 2500; ctrl 20" 10 0,0,1280,46 'theme = "Dark"\n'
. "$(dirname "$(realpath "$0")")/lib.sh"; serve; trap unserve EXIT
before=$1 pause=$2 crop=$3; config film "${4:-}"; shift $(($# < 4 ? $# : 4))
go film film "move 1200 1000; $before; $(for i in 0 1 2 3 4 5 6 7; do echo "shot @/film$i.raw; wait $pause;"; done)" "$@"
python3 - "$WORK" "$crop" <<'PY'
import sys
from PIL import Image
S=sys.argv[1]; c=tuple(map(int,sys.argv[2].split(',')))
ims=[Image.frombytes('RGB',(2560,1440),open(f'{S}/film{i}.raw','rb').read()).crop(c) for i in range(8)]
w,h=ims[0].size; n=max(1,min(4,2000//w)); o=Image.new('RGB',(n*(w+6),-(-8//n)*(h+6)),(255,0,255))
for i,im in enumerate(ims): o.paste(im,(i%n*(w+6),i//n*(h+6)))
o.save(S+'/film.png')
PY
