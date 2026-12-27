#!/usr/bin/env python3
"""Says which game runs on this computer; exit code 1 if none does. Under Wine and Proton any Windows program counts that
does not come with Windows or Proton; otherwise what Steam has started, and whatever runs in gamescope."""
import os, re, sys

def game(argv):
    program = argv[0]
    if re.search(r'\.exe$', program, re.I):
        if not re.search(r'[\\/]windows[\\/]|proton[^\\/]*[\\/]files[\\/]|UnityCrashHandler', program, re.I): return re.split(r'[\\/]', program)[-1]
    elif any(a.startswith('AppId=') for a in argv) and 'SteamLaunch' in argv: return 'a game from Steam'
    elif os.path.basename(program) in ('gamescope', 'gamescope-wl'): return 'gamescope'

for p in filter(str.isdigit, os.listdir('/proc')):
    try: argv = open(f'/proc/{p}/cmdline', errors='replace').read().rstrip('\0').split('\0')
    except OSError: continue
    if name := game(argv): print(name); sys.exit(0)
sys.exit(1)
