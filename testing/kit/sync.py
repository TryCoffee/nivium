# For sync.sh. usage: sync.py WHAT ...
#   join SERVER PASSWORD DATA:NAME...   makes a place on the server and writes the sync.json of these data folders, as if the
#                                       user had set them up. The keys are worked out here once more, apart from the browser.
#   second PID FOLDER DATA CONFIG COMMAND...   runs COMMAND as another computer's browser beside the one with this PID: in the
#                                       same test desktop (all of its environment), with a profile of its own
#   seen PLACES N                       writes N pages ("Old page 0"...) into this places.json, one each six hours back from now
#   wait SECONDS FILE TEXT|!TEXT        until FILE has the text (or not any more; mark:URL: that bookmark); says after how many seconds, or "never"
import hashlib, json, os, sys, time, urllib.request
what, *a = sys.argv[1:]
if what == 'join':
    server, password, *computers = a
    letters = lambda d: ''.join('abcdefghijkmnpqrstuvwxyz23456789'[int((''.join(f'{x:08b}' for x in d) + '0000')[i:i + 5], 2)] for i in range(0, len(d) * 8, 5))
    secret = os.urandom(20); derive = lambda w: hashlib.sha256(b'nivium-sync 1 ' + w.encode() + b'\0' + secret).digest()
    code = letters(secret) + letters(derive('check'))[:4]; code = '-'.join(code[i:i + 4] for i in range(0, 36, 4))
    ask = urllib.request.Request(f'http://{server}/v1/{derive("vault")[:16].hex()}', method='PUT', headers={'Authorization': 'Bearer ' + derive('token').hex(), 'Nivium-Password': password})
    urllib.request.urlopen(ask).read()
    for i, c in enumerate(computers):
        data, name = c.split(':')
        json.dump({'server': f'http://{server}/', 'secret': code, 'device': f'{i}' * 16, 'name': name, 'bookmarks': True, 'settings': True, 'tabs': True, 'history': True}, open(f'{data}/browser/sync.json', 'w'))
elif what == 'seen':
    d = json.load(open(a[0])); now = int(time.time())
    d['history'] += [{'url': f'https://old{i}.example/', 'title': f'Old page {i}', 'visits': 1, 'last': now - 21600 * (i + 1)} for i in range(int(a[1]))]
    json.dump(d, open(a[0], 'w'))
elif what == 'second':
    pid, folder, data, config, *command = a
    env = dict(v.split('=', 1) for v in open(f'/proc/{pid}/environ').read().split('\0') if '=' in v)
    assert env['LATENCY_BENCH'] == env['XDG_RUNTIME_DIR']   # the test desktop, never the real one
    env |= {'XDG_DATA_HOME': f'{folder}/data-{data}', 'XDG_CONFIG_HOME': f'{folder}/cfg-{config}', 'PIDFILE': f'{folder}/pid-{data}'}
    if os.fork(): sys.exit()
    os.setsid(); log = os.open(f'{folder}/run-{data}.log', os.O_WRONLY | os.O_CREAT, 0o644); os.dup2(log, 1); os.dup2(log, 2)
    os.execvpe(command[0], command, env)
elif what == 'wait':
    seconds, file, text = a; since = time.monotonic(); gone = text.startswith('!'); text = text.lstrip('!')
    while (t := time.monotonic() - since) < float(seconds):
        try:
            words = open(file, errors='replace').read()
            there = any(text[5:] in b['url'] for b in json.loads(words)['bookmarks']) if text.startswith('mark:') else text in words
        except (OSError, ValueError): there = False
        if there != gone: print(f'{t:.1f}'); sys.exit()
        time.sleep(.05)
    print('never')
