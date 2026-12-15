#!/bin/bash
# Speedometer 3.1 (5 rounds), browsers taking turns. usage: speedometer.sh ROUNDS NAME=BROWSER...
# The scores are in the pictures: $WORK/sp-NAME-N.raw, all together in $WORK/sheet.png.
. "$(dirname "$(realpath "$0")")/lib.sh"; n=$1; shift; shots=()
for i in $(seq "$n"); do for x in "$@"; do
  name=${x%%=*}; B=${x#*=}; go "sp-$name" plain "wait 80000; shot @/sp-$name-$i.raw" 'https://browserbench.org/Speedometer3.1/?startAutomatically=true&iterationCount=5'; shots+=("sp-$name-$i")
done; done
python3 - "$WORK" "${shots[@]}" <<'PY'
import sys
from PIL import Image,ImageDraw
S,n=sys.argv[1],sys.argv[2:]; c=Image.new('RGB',(1640,-(-len(n)//2)*460),(255,0,255))
for i,f in enumerate(n):
    im=Image.frombytes('RGB',(2560,1440),open(f'{S}/{f}.raw','rb').read()).crop((680,180,1880,1260)).resize((500,450)); x,y=(i%2)*820,(i//2)*460
    c.paste(im,(x+300,y)); ImageDraw.Draw(c).text((x+10,y+200),f,fill=(255,255,255),font_size=30)
c.save(S+'/sheet.png')
PY
