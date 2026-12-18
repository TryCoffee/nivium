# Our bookmarks in places.json (folders: id, name, parent; the bar is folder 0). usage: bookmarks.py places.json [WHAT]
#   (nothing)      one line per bookmark, in each folder's order: "folder/folder/title<TAB>url" (the bar's own: "title<TAB>url")
#   folders        one line per folder: its path
#   old N          writes N bookmarks ("Bookmark 01"...) the old, flat way, without folders
#   make JSON      writes these: {"folders": [[id, name, parent]...], "bookmarks": [[title, url, folder]...]}
import json, os, sys
path, what = sys.argv[1], sys.argv[2:]
d = json.load(open(path)) if os.path.exists(path) else {'history': []}
if what[:1] == ['old']:
    d['bookmarks'] = [{'url': f'https://b{i:02}.example/', 'title': f'Bookmark {i:02}', 'added': 1767225600 + i} for i in range(1, int(what[1]) + 1)]
    d.pop('folders', None); json.dump(d, open(path, 'w')); sys.exit()
if what[:1] == ['make']:
    spec = json.loads(what[1])
    d['folders'] = [{'id': i, 'name': n, 'parent': p, 'place': k} for k, (i, n, p) in enumerate(spec.get('folders', []))]
    d['bookmarks'] = [{'url': u, 'title': t, 'added': 1767225600, 'folder': f, 'place': k} for k, (t, u, f) in enumerate(spec['bookmarks'])]
    json.dump(d, open(path, 'w')); sys.exit()
folders = {f['id']: f for f in d.get('folders', [])}
def where(i, seen=()):
    if i == 0 or i not in folders or i in seen: return [] if i == 0 else [f'?{i}']
    return where(folders[i]['parent'], seen + (i,)) + [folders[i]['name']]
if what[:1] == ['folders']:
    for i in sorted(folders, key=lambda i: (where(folders[i]['parent']), folders[i].get('place', 0))): print('/'.join(where(i)))
    sys.exit()
for b in sorted(d.get('bookmarks', []), key=lambda b: (where(b.get('folder', 0)), b.get('place', 0))):
    print('/'.join(where(b.get('folder', 0)) + [b['title']]) + '\t' + b['url'])
