# A stand-in for KDE's KWallet on the private bus, with the key of the made-up Brave. usage: wallet.py LOG [refuse]
# refuse: it does not open (the user said no). LOG: what it was asked.
import os, sys, dbus, dbus.service, dbus.mainloop.glib
from gi.repository import GLib
real = f'/run/user/{os.getuid()}/'
if real in os.environ.get('DBUS_SESSION_BUS_ADDRESS', real): sys.exit('refusing: this is the real session bus')
from otherbrowser import SECRET
FOLDER, KEY, HANDLE = 'Brave Keys', 'Brave Safe Storage', 7
log = open(sys.argv[1], 'a', buffering=1); refuse = 'refuse' in sys.argv
def method(takes, gives):
    def made(f):
        def call(self, *a): r = f(self, *a); print(f.__name__, *a[:3], '->', 'the key' if f.__name__ == 'readPassword' and r else r, file=log); return r
        call.__name__ = f.__name__; call.__signature__ = __import__('inspect').signature(f)
        return dbus.service.method('org.kde.KWallet', in_signature=takes, out_signature=gives)(call)
    return made
class Wallet(dbus.service.Object):
    @method('', 'b')
    def isEnabled(self): return True
    @method('', 's')
    def networkWallet(self): return 'kdewallet'
    @method('ss', 'b')
    def folderDoesNotExist(self, wallet, folder): return (wallet, folder) != ('kdewallet', FOLDER)
    @method('sss', 'b')
    def keyDoesNotExist(self, wallet, folder, key): return (wallet, folder, key) != ('kdewallet', FOLDER, KEY)
    @method('sxs', 'i')
    def open(self, wallet, window, app): return -1 if refuse else HANDLE
    @method('isss', 's')
    def readPassword(self, handle, folder, key, app): return SECRET.decode() if (handle, folder, key) == (HANDLE, FOLDER, KEY) else ''
    @method('ibs', 'i')
    def close(self, handle, force, app): return 0
dbus.mainloop.glib.DBusGMainLoop(set_as_default=True); bus = dbus.SessionBus()
name = dbus.service.BusName('org.kde.kwalletd6', bus, do_not_queue=True); Wallet(bus, '/modules/kwalletd6'); print('here', file=log)
GLib.MainLoop().run()
