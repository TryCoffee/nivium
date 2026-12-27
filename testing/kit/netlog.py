# Lists what went out, from a --log-net-log file: requests, and servers that were only connected to (CONNECT). Fails if the
# log cannot be read.
import json,sys,collections
raw=open(sys.argv[1],errors='replace').read().rstrip()
# A browser that was stopped leaves the end off: nothing missing, `}`, `]}`, or half a line more (of the events, or of what follows them).
for text in raw, raw+'}', raw.rstrip(',')+'}', raw.rstrip(',')+']}', raw.rpartition('\n')[0].rstrip().rstrip(',')+']}', raw.rpartition('\n')[0].rstrip().rstrip(',')+'}':
    try: d=json.loads(text); break
    except ValueError: pass
else: print('the log cannot be read'); sys.exit(1)
et={v:k for k,v in d['constants']['logEventTypes'].items()}
urls=collections.Counter(); asked=set(); met=set(); server=lambda u: '/'.join(u.split('/')[:3])+'/'
for e in d['events']:
    p=e.get('params') or {}
    if et.get(e['type'])=='URL_REQUEST_START_JOB' and 'url' in p: urls[(p.get('method','GET'),p['url'][:170])]+=1; asked.add(server(p['url']))
    if et.get(e['type'])=='HTTP_STREAM_JOB_CONTROLLER' and 'url' in p: met.add(server(p['url']))
for u in met-asked: urls[('CONNECT',u)]+=1
for (m,u),n in sorted(urls.items(), key=lambda x:x[0][1]):
    if 'localhost' not in u and not u.startswith(('data:','chrome','file:','devtools')): print(n,m,u)
