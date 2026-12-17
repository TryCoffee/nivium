# Reads a screenshot of the test desktop (raw RGB, 2560x1440). usage: screen.py WHAT RAW ...
#   text RAW X Y W H        the words in that box (tesseract, English or Polish)
#   find RAW WORDS [X Y W H]  the middle of these words in the box (the left-most if more), "X Y"; nothing if not there
#   title RAW X Y W H       the one line of words in the box
#   shape RAW X Y W H       the middle of what is drawn in the box (differs from its most common colour)
#   size RAW X Y W H        how wide and high that is, "W H"
#   toggle RAW Y            the middle of the right-most switch (blue when on, grey when off) in the line at Y
#   tabs RAW                the tabs' titles, "a|b"
#   drawn RAW X Y W H       how many pixels in the box differ from its most common colour
#   rows RAW X Y W H        the words in the box, line by line from the top: "a|b"
#   colour RAW X Y          the colour there, rrggbb
#   begins RAW Y RRGGBB     where this colour begins in line Y, from the left: the first of 20 such pixels in a row
import subprocess, sys, tempfile
from PIL import Image
what, raw, *a = sys.argv[1:]
im = Image.frombytes('RGB', (2560, 1440), open(raw, 'rb').read())
box = lambda v: (int(v[0]), int(v[1]), int(v[0]) + int(v[2]), int(v[1]) + int(v[3]))
LANG = next(l for l in ('eng', 'pol') if l in subprocess.run(['tesseract', '--list-langs'], capture_output=True, text=True).stdout.split())
def ocr(b, mode):
    part = im.crop(b).convert('L'); part = part.resize((part.width * 3, part.height * 3), Image.BICUBIC)
    with tempfile.NamedTemporaryFile(suffix='.png') as f:
        part.save(f.name)
        return subprocess.run(['tesseract', f.name, '-', '--psm', mode, '-l', LANG] + (['tsv'] if mode == '11' else []), capture_output=True, text=True).stdout
def words(b):   # (text, x, y, w, h) in screen pixels
    out = []
    for l in ocr(b, '11').splitlines()[1:]:
        f = l.split('\t')
        if len(f) == 12 and f[11].strip() and float(f[10]) > 30:
            out.append((f[11].strip(), b[0] + int(f[6]) / 3, b[1] + int(f[7]) / 3, int(f[8]) / 3, int(f[9]) / 3))
    return out
if what == 'text':
    print(' '.join(ocr(box(a), '6').split()))
elif what == 'find':
    want = a[0].split(); found = words(box(a[1:5]) if len(a) > 1 else (0, 0, 2560, 1440))
    hits = []
    for i in range(len(found) - len(want) + 1):
        run = found[i:i + len(want)]
        if [w[0].lower().strip('.,:') for w in run] == [w.lower() for w in want] and all(abs(r[2] - run[0][2]) < 15 for r in run):
            x0, x1 = run[0][1], run[-1][1] + run[-1][3]; hits.append((round((x0 + x1) / 2), round(run[0][2] + run[0][4] / 2)))
    if hits: print(*min(hits))
elif what == 'title':
    print(' '.join(ocr(box(a), '7').split()))
elif what in ('shape', 'size'):
    b = box(a); part = im.crop(b); common = max(part.getcolors(1 << 24))[1]
    pts = [(x, y) for y in range(part.height) for x in range(part.width) if max(abs(part.getpixel((x, y))[i] - common[i]) for i in range(3)) > 24]
    if pts and what == 'size': print(max(p[0] for p in pts) - min(p[0] for p in pts) + 1, max(p[1] for p in pts) - min(p[1] for p in pts) + 1)
    elif pts: print(b[0] + (min(p[0] for p in pts) + max(p[0] for p in pts)) // 2, b[1] + (min(p[1] for p in pts) + max(p[1] for p in pts)) // 2)
elif what == 'toggle' and a and a[0]:
    y = int(a[0]); switch = lambda p: (p[2] > 150 and p[2] - p[0] > 80) or (abs(p[0] - p[1]) < 10 and abs(p[1] - p[2]) < 10 and 195 < p[0] < 215)
    found = [(x, yy) for yy in range(y - 6, y + 30) for x in range(800, 2540) if switch(im.getpixel((x, yy)))]
    xs = sorted({x for x, _ in found}); groups = []   # the switch-coloured shapes, side by side
    for x in xs:
        if groups and x - groups[-1][-1] <= 6: groups[-1].append(x)
        else: groups.append([x])
    for g in reversed(groups):   # the right-most that is as wide and tall as a switch
        ys = [yy for x, yy in found if g[0] <= x <= g[-1]]
        if 20 <= g[-1] - g[0] <= 70 and max(ys) - min(ys) >= 10: print((g[0] + g[-1]) // 2, (min(ys) + max(ys)) // 2); break
elif what == 'tabs':
    titles = []; last = None
    for t, x, y, w, h in words((0, 0, 2380, 46)):
        if len(t) < 2: continue   # the close buttons, the dot, +
        if last is not None and x - last < 30: titles[-1] += ' ' + t
        else: titles.append(t)
        last = x + w
    print('|'.join(titles))
elif what == 'drawn':
    part = im.crop(box(a)); colours = part.getcolors(1 << 24); common = max(colours)[1]
    print(sum(n for n, c in colours if max(abs(c[i] - common[i]) for i in range(3)) > 24))
elif what == 'rows':
    lines = []
    for t, x, y, w, h in sorted(words(box(a)), key=lambda f: f[2] + f[4] / 2):
        if len(t) < 2: continue
        middle = y + h / 2
        if lines and abs(middle - lines[-1][0]) < 12: lines[-1][1].append((x, t))
        else: lines.append((middle, [(x, t)]))
    print('|'.join(' '.join(t for _, t in sorted(l)) for _, l in lines))
elif what == 'colour':
    print('%02x%02x%02x' % im.getpixel((int(a[0]), int(a[1]))))
elif what == 'begins':
    want = bytes.fromhex(a[1]); same = 0
    for x in range(2560):
        same = same + 1 if all(abs(p - q) <= 8 for p, q in zip(im.getpixel((x, int(a[0]))), want)) else 0
        if same == 20: print(x - 19); break
