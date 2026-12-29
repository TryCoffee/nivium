#!/usr/bin/env python3
"""The licences of the Rust libraries compiled into the browser, as the packages carry them.
usage: rust-licenses.py TARGET > RUST-CREDITS.txt (in the sources; TARGET as rustc names it: x86_64-unknown-linux-gnu)"""
import json, os, re, shutil, subprocess, sys

target = sys.argv[1]
cargo = shutil.which('cargo') or os.path.expanduser('~/.cargo/bin/cargo')
meta = json.loads(subprocess.run([cargo, 'metadata', '--locked', '--format-version', '1', '--filter-platform', target], check=True, capture_output=True).stdout)
packages = {p['id']: p for p in meta['packages']}
nodes = {n['id']: n for n in meta['resolve']['nodes']}
# What ends up in the programs: not what only helps to build it, or is only for its tests.
found, look = set(), [i for i in meta['workspace_members'] if packages[i]['name'] in ('browser', 'browser-chromium')]
ours = set(look)
while look:
    i = look.pop()
    if i in found: continue
    found.add(i)
    proc = any('proc-macro' in t['kind'] for t in packages[i]['targets'])
    if not proc:
        look += [d['pkg'] for d in nodes[i]['deps'] if any(k['kind'] is None for k in d['dep_kinds'])]

# Code taken over from others, not as a library: its first line says what it is.
texts, missing = {}, []
taken = os.path.join(os.path.dirname(os.path.dirname(os.path.abspath(__file__))), 'ui', 'licenses')
for f in sorted(os.listdir(taken)):
    name, _, text = open(os.path.join(taken, f), encoding='utf-8').read().partition('\n')
    texts.setdefault(text.strip(), []).append(name)
for p in sorted((packages[i] for i in found - ours), key=lambda p: (p['name'], p['version'])):
    folder = os.path.dirname(p['manifest_path']); name = f"{p['name']} {p['version']}"
    # Of several crates in one repository, some leave the file to its root.
    places = [folder] + ([os.path.dirname(folder)] if '/git/checkouts/' in folder else [])
    files = []
    for place in places:
        files = [os.path.join(place, f) for f in sorted(os.listdir(place)) if re.match(r'(?i)(licen[cs]e|copying|notice|copyright|unlicense)', f) and os.path.isfile(os.path.join(place, f))]
        if files: break
    if not files:
        missing.append(f"{name}: {p['license'] or 'see its sources'}; {', '.join(p['authors']) or 'its authors'}; {p['repository'] or ''}".rstrip('; '))
    for f in files:
        texts.setdefault(open(f, encoding='utf-8', errors='replace').read().strip(), []).append(name)

print('Nivium contains these Rust libraries. Each licence is below the names of those that are under it.\n')
for p in sorted((packages[i] for i in found - ours), key=lambda p: (p['name'], p['version'])):
    print(f"{p['name']} {p['version']}: {p['license'] or 'see below'}")
if missing:
    print('\nWithout a licence file of their own; the texts of these licences are below, too:\n' + '\n'.join(missing))
for text, names in sorted(texts.items(), key=lambda t: t[1][0]):
    print(f"\n{'=' * 100}\n{', '.join(dict.fromkeys(names))}\n{'-' * 100}\n{text}")
