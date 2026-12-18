# One click at a place of the test desktop, from steer.py (tap, rtap, mtap, stap, ctap). usage: pointer.py X Y left|right|middle [shift|ctrl]
# A pointer of its own (and for Shift a keyboard), through the same protocols as the bench's probe. Needs pywayland; the
# protocols' descriptions come with the probe's crates.
import glob, importlib, os, subprocess, sys, tempfile, time
if not os.environ.get('LATENCY_BENCH') or os.environ['LATENCY_BENCH'] != os.environ.get('XDG_RUNTIME_DIR'): sys.exit('refusing: this is not a test desktop')
x, y, button = int(sys.argv[1]), int(sys.argv[2]), {'left': 0x110, 'right': 0x111, 'middle': 0x112}[sys.argv[3]]; shift = next(({'shift': (42, 1), 'ctrl': (29, 4)}[m] for m in sys.argv[4:] if m in ('shift', 'ctrl')), None)
def described(name):
    found = sorted(glob.glob(os.path.expanduser(f'~/.cargo/registry/src/*/wayland-protocols-*/**/{name}-unstable-v1.xml'), recursive=True))
    return found[-1] if found else sys.exit(f'no description of {name}')
made = tempfile.TemporaryDirectory(); os.mkdir(made.name + '/made')
core = ['/usr/share/wayland/wayland.xml', described('wlr-virtual-pointer'), described('virtual-keyboard')]
subprocess.run([sys.executable, '-m', 'pywayland.scanner', '-i', *core, '-o', made.name + '/made'], check=True)
sys.path.insert(0, made.name)
from pywayland.client import Display
load = lambda module, name: getattr(importlib.import_module('made.' + module), name)
Seat, Pointers, Keyboards = load('wayland', 'WlSeat'), load('wlr_virtual_pointer_unstable_v1', 'ZwlrVirtualPointerManagerV1'), load('virtual_keyboard_unstable_v1', 'ZwpVirtualKeyboardManagerV1')
if sys.argv[-1] == 'check': sys.exit(print('the protocols are there'))
now = lambda: int(time.monotonic() * 1000) & 0xffffffff
display = Display(); display.connect(); registry = display.get_registry(); got = {}
def there(registry, name, interface, version):
    for wanted in (Seat, Pointers) + ((Keyboards,) if shift else ()):
        if interface == wanted.name: got[interface] = registry.bind(name, wanted, 1)
registry.dispatcher['global'] = there; display.roundtrip()
seat = got[Seat.name]; pointer = got[Pointers.name].create_virtual_pointer(seat)
if shift:
    keyboard = got[Keyboards.name].create_virtual_keyboard(seat)
    with tempfile.TemporaryFile() as f:
        f.write(open(os.environ['XDG_RUNTIME_DIR'] + '/keymap', 'rb').read() + b'\0'); f.flush(); keyboard.keymap(1, f.fileno(), f.tell()); display.roundtrip()
    keyboard.key(now(), shift[0], 1); keyboard.modifiers(shift[1], 0, 0, 0); display.roundtrip()
pointer.motion_absolute(now(), x, y, 2560, 1440); pointer.frame(); display.roundtrip(); time.sleep(.15)
for down in 1, 0: pointer.button(now(), button, down); pointer.frame(); display.roundtrip(); time.sleep(.04)
if shift: keyboard.modifiers(0, 0, 0, 0); keyboard.key(now(), shift[0], 0); display.roundtrip()
time.sleep(.05); display.disconnect()
