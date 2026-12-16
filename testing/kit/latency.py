# Median and p95 (ms) of the typing and click samples of bench runs whose name (or path) begins with each argument.
import collections, glob, os, sys
for pat in sys.argv[1:]:
    d=collections.defaultdict(list); lost=0
    for f in sorted(glob.glob(os.path.join('',pat+'*.txt'))):
        for i,l in enumerate(open(f)):
            n,v=l.split()
            if v=='lost': lost+=1
            elif i%44>=4: d[n].append(float(v))
    print(os.path.basename(pat), {n:(round(sorted(v)[len(v)//2],1), round(sorted(v)[int(len(v)*.95)],1)) for n,v in d.items()}, 'n',{n:len(v) for n,v in d.items()}, 'lost', lost)
