# Lets a run wait for what happens instead of for a time. usage: steer.py WORK DATA SHELL "command; command"
# (from lib.sh). Writes WORK/script for the probe, then stays in the background. Besides the probe's commands:
#   until N [COUNTx] REGEX   go on once that many lines of the pages' reports match, after N seconds at the latest
#   served N [COUNTx] REGEX  the same, for the pages asked for
#   exists N FILE            the same, once the file is there
#   do FILE                  runs this script, with the browser's XDG_RUNTIME_DIR, and goes on when it has ended
#   gone N                   the same, once nothing of the browser is left
# At the end it notes what is left of the browser (WORK/left) and stops it. WORK/late: what did not happen in time.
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
def run(file):
    env = dict(v.split('=', 1) for v in open('/proc/' + open(work + '/pid').read().strip() + '/environ', errors='replace').read().split('\0') if '=' in v)
    return subprocess.run(['bash', file], env=os.environ | {'XDG_RUNTIME_DIR': env['XDG_RUNTIME_DIR']}).returncode == 0
gates, script = [], []
for c in (c.strip().replace('@/', work + '/') for c in (commands + '; end').split(';')):
    word, _, rest = c.partition(' ')
    if word not in ('until', 'served', 'exists', 'do', 'gone', 'end'): script.append(c); continue
    if word == 'end': seconds, met = 5, lambda: not left()
    elif word == 'do': seconds, met = 0, lambda w=rest: run(w)
    else:
        n, _, what = rest.partition(' '); seconds = float(n)
        if word in ('until', 'served'):
            m = re.match(r'(\d+)x ', what)
            met = lambda f='/log' if word == 'until' else '/log.served', n=int(m[1]) if m else 1, w=what[m.end():] if m else what: lines(f, n, w)
        else: met = (lambda w=what: os.path.exists(w)) if word == 'exists' else lambda: not left()
    pipes = [f'{work}/gate-{len(gates)}{x}' for x in 'ab']
    for p in pipes:
        if os.path.lexists(p): os.remove(p)
        os.mkfifo(p); script.append('shot ' + p)
    gates.append((c, seconds, met, pipes))
for f in 'left', 'late', 'pid':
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
    if not done and what != 'end': open(work + '/late', 'a').write(f'{what}\n')
    drain(go_on)
