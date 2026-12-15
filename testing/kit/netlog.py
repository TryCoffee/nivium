# Lists what went out, from a --log-net-log file.
import json,sys,re,collections
raw=open(sys.argv[1]).read()
try: d=json.loads(raw)
except Exception: d=json.loads(raw.rstrip().rstrip(',')+']}')
et={v:k for k,v in d['constants']['logEventTypes'].items()}
urls=collections.Counter()
for e in d['events']:
    p=e.get('params') or {}
    if et.get(e['type'])=='URL_REQUEST_START_JOB' and 'url' in p: urls[(p.get('method','GET'),p['url'][:170])]+=1
for (m,u),n in sorted(urls.items(), key=lambda x:x[0][1]):
    if 'localhost' not in u and not u.startswith(('data:','chrome','file:','devtools')): print(n,m,u)
