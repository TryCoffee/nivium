# A program on the test desktop that drags and takes drops, like a file manager or a chat app would: for
# checking what goes between the browser's pages and other programs. Pure Python; it reads the protocols
# from the system's XML files. Run it in the test desktop (steer.py's `do`, in the background).
#   wayclient.py drag FILE TYPE...   a window; a press on it drags FILE's bytes, offered as these types.
#                                    Says on stdout what the target took ("send TYPE"), and how it ended.
#   wayclient.py drop LOG            a window that takes any drop: writes to LOG the types offered ("types A B"),
#                                    then each of text/uri-list, text/plain;charset=utf-8, text/html,
#                                    image/png that was offered ("data TYPE N BYTES: first 200 as text").
# Its window is a plain colour: green for drag, blue for drop.
import array, os, socket, struct, sys, xml.etree.ElementTree as ET

FILES = ['/usr/share/wayland/wayland.xml', '/usr/share/wayland-protocols/stable/xdg-shell/xdg-shell.xml']
WANTED = ['text/uri-list', 'text/plain;charset=utf-8', 'text/html', 'image/png']

# interface -> ([requests], [events]); each a (name, [(type, interface)])
PROTO = {}
for f in FILES:
    for i in ET.parse(f).getroot().iter('interface'):
        msgs = lambda tag: [(m.get('name'), [(a.get('type'), a.get('interface')) for a in m.iter('arg')]) for m in i.iter(tag)]
        PROTO[i.get('name')] = (msgs('request'), msgs('event'))

class Wayland:
    def __init__(self):
        path = os.path.join(os.environ['XDG_RUNTIME_DIR'], os.environ.get('WAYLAND_DISPLAY', 'wayland-0'))
        self.sock = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM); self.sock.connect(path)
        self.objects = {1: 'wl_display'}; self.next = 2; self.handlers = {}; self.buf = b''; self.fds = []

    def new(self, interface):
        oid = self.next; self.next += 1; self.objects[oid] = interface; return oid

    def send(self, oid, request, *args):
        names = PROTO[self.objects[oid]][0]
        opcode = next(i for i, (n, _) in enumerate(names) if n == request)
        body, fds = b'', []
        for (kind, _), value in zip(names[opcode][1], [] if request == 'bind' else args):
            if kind in ('int', 'fixed'):
                body += struct.pack('=i', int(value * 256) if kind == 'fixed' else value)
            elif kind in ('uint', 'object', 'new_id'):
                body += struct.pack('=I', value or 0)
            elif kind == 'string' and value is None:
                body += struct.pack('=I', 0)
            elif kind == 'string':
                b = value.encode() + b'\0'; body += struct.pack('=I', len(b)) + b + b'\0' * (-len(b) % 4)
            elif kind == 'array':
                body += struct.pack('=I', len(value)) + value + b'\0' * (-len(value) % 4)
            elif kind == 'fd':
                fds.append(value)
        if request == 'bind':   # a new_id without interface: interface name and version go first
            iface, version, new = args[1:]
            b = iface.encode() + b'\0'
            body = struct.pack('=I', args[0]) + struct.pack('=I', len(b)) + b + b'\0' * (-len(b) % 4) + struct.pack('=II', version, new)
        msg = struct.pack('=II', oid, (len(body) + 8) << 16 | opcode) + body
        anc = [(socket.SOL_SOCKET, socket.SCM_RIGHTS, array.array('i', fds))] if fds else []
        self.sock.sendmsg([msg], anc)

    def on(self, oid, event, handler):
        self.handlers[(oid, event)] = handler

    def dispatch(self):
        data, anc, _, _ = self.sock.recvmsg(65536, socket.CMSG_SPACE(16 * 4))
        if not data:
            sys.exit(0)
        for level, kind, fds in anc:
            if level == socket.SOL_SOCKET and kind == socket.SCM_RIGHTS:
                self.fds += list(array.array('i', fds[:len(fds) - len(fds) % 4]))
        self.buf += data
        while len(self.buf) >= 8:
            oid, word = struct.unpack('=II', self.buf[:8]); size, opcode = word >> 16, word & 0xffff
            if len(self.buf) < size:
                break
            body, self.buf = self.buf[8:size], self.buf[size:]
            interface = self.objects.get(oid)
            if interface is None:
                continue
            name, kinds = PROTO[interface][1][opcode]
            args, at = [], 0
            for kind, iface in kinds:
                if kind in ('int', 'fixed'):
                    v = struct.unpack_from('=i', body, at)[0]; at += 4; args.append(v / 256 if kind == 'fixed' else v)
                elif kind in ('uint', 'object'):
                    args.append(struct.unpack_from('=I', body, at)[0]); at += 4
                elif kind == 'new_id':
                    v = struct.unpack_from('=I', body, at)[0]; at += 4; self.objects[v] = iface; args.append(v)
                elif kind in ('string', 'array'):
                    n = struct.unpack_from('=I', body, at)[0]; at += 4
                    v = body[at:at + n]; at += n + (-n % 4); args.append(v[:-1].decode(errors='replace') if kind == 'string' and n else v)
                elif kind == 'fd':
                    args.append(self.fds.pop(0))
            if interface == 'wl_display' and name == 'error':
                sys.exit(f'protocol error: {args}')
            h = self.handlers.get((oid, name))
            if h:
                h(*args)

w = Wayland()
registry, globals_ = w.new('wl_registry'), {}
w.send(1, 'get_registry', registry)
w.on(registry, 'global', lambda name, iface, version: globals_.setdefault(iface, (name, version)))
done = w.new('wl_callback'); w.send(1, 'sync', done)
synced = []
w.on(done, 'done', lambda _: synced.append(1))
while not synced:
    w.dispatch()

def bind(iface, version):
    name, have = globals_[iface]; oid = w.new(iface); w.send(registry, 'bind', name, iface, min(version, have), oid); return oid

compositor, shm, wm, seat, ddm = bind('wl_compositor', 4), bind('wl_shm', 1), bind('xdg_wm_base', 1), bind('wl_seat', 5), bind('wl_data_device_manager', 3)
w.on(wm, 'ping', lambda serial: w.send(wm, 'pong', serial))
pointer = w.new('wl_pointer'); w.send(seat, 'get_pointer', pointer)
device = w.new('wl_data_device'); w.send(ddm, 'get_data_device', device, seat)

mode = sys.argv[1]
surface = w.new('wl_surface'); w.send(compositor, 'create_surface', surface)
xdg = w.new('xdg_surface'); w.send(wm, 'get_xdg_surface', xdg, surface)
top = w.new('xdg_toplevel'); w.send(xdg, 'get_toplevel', top); w.send(top, 'set_title', f'wayclient {mode}')
size = [200, 200]
w.on(top, 'configure', lambda width, height, states: size.__setitem__(slice(None), [width or 200, height or 200]))

def paint(serial):
    w.send(xdg, 'ack_configure', serial)
    width, height = size; stride = width * 4
    fd = os.memfd_create('wayclient'); os.ftruncate(fd, stride * height)
    os.pwrite(fd, (b'\x60\xc0\x60\xff' if mode == 'drag' else b'\xd0\x80\x40\xff') * (width * height), 0)
    pool = w.new('wl_shm_pool'); w.send(shm, 'create_pool', pool, fd, stride * height)
    buffer = w.new('wl_buffer'); w.send(pool, 'create_buffer', buffer, 0, width, height, stride, 0)   # argb8888
    w.send(pool, 'destroy'); os.close(fd)
    w.send(surface, 'attach', buffer, 0, 0); w.send(surface, 'damage', 0, 0, width, height); w.send(surface, 'commit')
w.on(xdg, 'configure', paint)
w.send(surface, 'commit')

if mode == 'drag':
    content, types = open(sys.argv[2], 'rb').read(), sys.argv[3:]
    def press(serial, time, button, state):
        if state != 1:
            return
        source = w.new('wl_data_source'); w.send(ddm, 'create_data_source', source)
        for t in types:
            w.send(source, 'offer', t)
        w.send(source, 'set_actions', 1)   # copy
        def send(mime, fd):
            print('send', mime, flush=True); os.write(fd, content); os.close(fd)
        w.on(source, 'send', send)
        w.on(source, 'target', lambda mime: print('target', mime or '-', flush=True))
        w.on(source, 'dnd_drop_performed', lambda: print('dropped', flush=True))
        w.on(source, 'dnd_finished', lambda: print('finished', flush=True))
        w.on(source, 'cancelled', lambda: print('cancelled', flush=True))
        w.send(device, 'start_drag', source, surface, 0, serial)
    w.on(pointer, 'button', press)
else:
    log = open(sys.argv[2], 'a', buffering=1)
    offers = {}
    def data_offer(offer):
        offers[offer] = []
        w.on(offer, 'offer', lambda mime: offers[offer].append(mime))
    w.on(device, 'data_offer', data_offer)
    current = {}
    def enter(serial, surf, x, y, offer):
        current.update(serial=serial, offer=offer)
        if offer:
            types = offers.get(offer, [])
            w.send(offer, 'accept', serial, next((t for t in WANTED if t in types), types[0] if types else None))
            w.send(offer, 'set_actions', 1, 1)
    w.on(device, 'enter', enter)
    def drop():
        offer = current.get('offer')
        if not offer:
            return
        types = offers.get(offer, [])
        log.write('types ' + ' '.join(types) + '\n')
        for t in (t for t in WANTED if t in types):
            r, wr = os.pipe(); w.send(offer, 'receive', t, wr); os.close(wr)
            got = b''
            while chunk := os.read(r, 1 << 16):
                got += chunk
            os.close(r)
            log.write(f'data {t} {len(got)} bytes: {got[:200].decode(errors="replace")!r}\n')
        w.send(offer, 'finish'); w.send(offer, 'destroy')
    w.on(device, 'drop', drop)

while True:
    w.dispatch()
