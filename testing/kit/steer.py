# Lets a run wait for what happens instead of for a time. usage: steer.py WORK DATA SHELL "command; command"
# (from lib.sh). Writes WORK/script for the probe, then stays in the background. Besides the probe's commands:
#   until N [COUNTx] REGEX   go on once that many lines of the pages' reports match, after N seconds at the latest
#   served N [COUNTx] REGEX  the same, for the pages asked for
#   exists N FILE            the same, once the file is there
#   do FILE                  runs this script in the test desktop (its XDG_RUNTIME_DIR, SWAYSOCK), goes on when it has ended
#   tap X Y W H WORDS        clicks in the middle of these words, which must be on the screen in this box; rtap with the right
#                            button, mtap with the middle one, stap with Shift, ctap with Ctrl; flip: the switch in the line of
#                            these words. WORDS|OTHER: those words in the line where the other words are. WORDS +N: N px right
#                            of them (for words OCR cannot read: white on blue)
#   gone N                   the same, once nothing of the browser is left
# At the end it notes what is left of the browser (WORK/left) and stops it. WORK/late: what did not happen in time.
# WORK/threads: what the browser and its engines were doing when something was late for the first time (needs gdb, and root).
# How: the probe writes a screenshot into a pipe, which blocks until somebody reads it.
import os, re, signal, subprocess, sys, time
work, data, shell, commands = sys.argv[1:]
home = f'XDG_DATA_HOME={work}/data-{data}'.encode()
def left():
    found = []
    for p in filter(str.isdigit, os.listdir('/proc')):
        try:
            if home in open(f'/proc/{p}/environ', 'rb').read().split(b'\0'): found.append(int(p))
        except OSError: pass
    return found
def lines(file, count, what):
    with open(work + file, errors='replace') as f: return sum(bool(re.search(what, l)) for l in f) >= count
def desktop():   # the test desktop's own variables; nothing if that is not certain: never the real one
    try: own = open('/proc/' + open(work + '/pid').read().strip() + '/environ', errors='replace').read()
    except OSError: return None   # the browser is gone: noted as late, or the probe would wait forever
    env = dict(v.split('=', 1) for v in own.split('\0') if '=' in v)
    test = {k: env[k] for k in ('XDG_RUNTIME_DIR', 'LATENCY_BENCH', 'SWAYSOCK', 'WAYLAND_DISPLAY') if k in env}
    safe = test.get('LATENCY_BENCH') == test.get('XDG_RUNTIME_DIR', '') and test.get('SWAYSOCK', '').startswith(test['XDG_RUNTIME_DIR'] + '/')
    return os.environ | test if safe else None
def run(file):
    env = desktop(); return env is not None and subprocess.run(['bash', file], env=env).returncode == 0
TAPS = {'tap': ['left'], 'rtap': ['right'], 'mtap': ['middle'], 'stap': ['left', 'shift'], 'ctap': ['left', 'ctrl'], 'flip': ['left']}
def tap(how, picture, box, words):
    kit = os.path.dirname(os.path.realpath(__file__)); env = desktop()
    ask = lambda *a: subprocess.run([sys.executable, kit + '/screen.py', *a], capture_output=True, text=True).stdout.split()
    shift = 0
    if re.fullmatch(r'.* [+-]\d+', words): words, shift = words.rsplit(' ', 1)[0], int(words.rsplit(' ', 1)[1])
    words, _, line = words.partition('|')
    if line:   # the line: its middle, then the words within 16 px of it
        y = ask('find', picture, line, *box); box = [box[0], str(int(y[1]) - 16), box[2], '32'] if y else None
    place = box and ask('find', picture, words, *box)
    if place: place = [str(int(place[0]) + shift), place[1]]
    if place and how == 'flip': place = ask('toggle', picture, place[1], box[0], box[2])
    return bool(place) and env is not None and subprocess.run([sys.executable, kit + '/pointer.py', *place, *TAPS[how]], env=env).returncode == 0
def threads():   # an engine that hangs is gone once the run is over, and may take a hundred runs to hang again
    with open(work + '/threads', 'w') as out:
        for p in left():
            try: args = open(f'/proc/{p}/cmdline', 'rb').read().split(b'\0')
            except OSError: continue
            # The browser and each engine's main process, not the ones they start for pages.
            if not re.search(rb'/(browser[^/]*|firefox-bin)$', args[0]) or any(re.match(rb'--?(type=|contentproc)', a) for a in args): continue
            print(f'\n===== {p}', os.fsdecode(b' '.join(args))[:300], file=out, flush=True)
            subprocess.run(['sudo', '-n', '-u', 'claude', 'sudo', '-n', 'timeout', '20', 'gdb', '-p', str(p), '-batch', '-ex', 'set pagination off',
                            '-ex', 'thread apply 1 bt 60', '-ex', 'thread apply all bt 25'], stdin=subprocess.DEVNULL, stdout=out, stderr=out)
gates, script = [], []
for c in (c.strip().replace('@/', work + '/') for c in (commands + '; end').split(';')):
    word, _, rest = c.partition(' ')
    if word not in ('until', 'served', 'exists', 'do', 'gone', 'end', *TAPS): script.append(c); continue
    if word == 'end': seconds, met = 5, lambda: not left()
    elif word == 'do': seconds, met = 0, lambda w=rest: run(w)
    elif word in TAPS:
        *box, words = rest.split(' ', 4); picture = f'{work}/look-{len(gates)}.raw'; script.append('shot ' + picture)
        assert all(b.isdigit() for b in box), c
        seconds, met = 0, lambda h=word, p=picture, b=box, w=words: tap(h, p, b, w)
    else:
        n, _, what = rest.partition(' '); seconds = float(n)
        if word in ('until', 'served'):
            m = re.match(r'(\d+)x ', what)
            met = lambda f='/log' if word == 'until' else '/log.served', n=int(m[1]) if m else 1, w=what[m.end():] if m else what: lines(f, n, w)
        else: met = (lambda w=what: os.path.exists(w)) if word == 'exists' else lambda: not left()
    pipes = [f'{work}/gate-{len(gates)}{x}' for x in 'ab']
    first = word in ('until', 'served') and not any(g[0].split()[0] in ('until', 'served') for g in gates)
    for p in pipes:
        if os.path.lexists(p): os.remove(p)
        os.mkfifo(p); script.append('shot ' + p)
    if first: script.append(f'shot {work}/first.raw')   # what the page looked like then: lib.sh checks that it is not all black
    gates.append((c, seconds, met, pipes))
for f in 'left', 'late', 'pid', 'threads':
    if os.path.exists(f'{work}/{f}'): os.remove(f'{work}/{f}')
open(work + '/script', 'w').write('\n'.join(script) + '\n')
if child := os.fork(): print(child); sys.exit()
os.setsid(); null = os.open(os.devnull, os.O_RDWR)
for i in 0, 1, 2: os.dup2(null, i)
signal.signal(signal.SIGALRM, lambda *_: os.path.exists(f'/proc/{shell}') or os._exit(1)); signal.setitimer(signal.ITIMER_REAL, 1, 1)
def drain(pipe):
    with open(pipe, 'rb') as f:
        while f.read(1 << 20): pass
for what, seconds, met, (here, go_on) in gates:
    drain(here)
    if what == 'end':
        still = left(); open(work + '/left', 'w').write(''.join(f'{p}\n' for p in still))
        try:
            main = int(open(work + '/pid').read())
            if main in still: os.kill(main, signal.SIGTERM)
        except (OSError, ValueError): pass
    until = time.monotonic() + seconds
    while not (done := met()) and time.monotonic() < until: time.sleep(.05)
    if not done and what != 'end':
        first = not os.path.exists(work + '/late'); open(work + '/late', 'a').write(f'{what}\n')
        if first: threads()
    drain(go_on)
