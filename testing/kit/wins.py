# The browser's windows in a picture of sway's tree (swaymsg -t get_tree). usage: wins.py TREE.json PID
# One line per window, left to right: "X Y W H focused fullscreen"; nothing more.
import json, sys
tree, pid = json.load(open(sys.argv[1])), int(sys.argv[2])
def walk(n):
    if n.get('pid') == pid and n.get('type') in ('con', 'floating_con'): yield n
    for c in n.get('nodes', []) + n.get('floating_nodes', []): yield from walk(c)
for w in sorted(walk(tree), key=lambda w: (w['rect']['x'], w['rect']['y'])):
    r = w['rect']; print(r['x'], r['y'], r['width'], r['height'], int(w.get('focused', False)), int(w.get('fullscreen_mode', 0) > 0))
