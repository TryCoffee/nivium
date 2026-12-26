# A stand-in for the desktop's notifications, on a test desktop's own bus: writes down what it is asked to show, and clicks
# on it after a second (not with "silent" as first argument). usage: notifier.py FILE [silent]
import os, sys
import dbus, dbus.service, dbus.mainloop.glib
from gi.repository import GLib
if os.environ.get('LATENCY_BENCH') is None or os.environ['LATENCY_BENCH'] != os.environ.get('XDG_RUNTIME_DIR'): sys.exit('refusing: this is not a test desktop')
NAME = 'org.freedesktop.Notifications'
dbus.mainloop.glib.DBusGMainLoop(set_as_default=True)
def write(line):
    with open(sys.argv[1], 'a') as f: f.write(line.replace('\n', '\\n') + '\n')
class Notifier(dbus.service.Object):
    count = 0
    @dbus.service.method(NAME, in_signature='', out_signature='as')
    def GetCapabilities(self): return ['body', 'body-markup', 'actions']
    @dbus.service.method(NAME, in_signature='susssasa{sv}i', out_signature='u')
    def Notify(self, program, replaces, icon, title, text, actions, hints, ms):
        self.count += 1; i = self.count; picture = hints.get('image-data')
        write(f'{program}: {title}: {text}; picture {f"{picture[0]}x{picture[1]}" if picture else "none"}')
        if 'silent' not in sys.argv: GLib.timeout_add(1000, self.click, i)
        return i
    def click(self, i): self.ActivationToken(i, 'token'); self.ActionInvoked(i, 'default'); return False
    @dbus.service.method(NAME, in_signature='u', out_signature='')
    def CloseNotification(self, i): write(f'closed {i}'); self.NotificationClosed(i, 3)
    @dbus.service.signal(NAME, signature='uu')
    def NotificationClosed(self, i, why): pass
    @dbus.service.signal(NAME, signature='us')
    def ActionInvoked(self, i, action): pass
    @dbus.service.signal(NAME, signature='us')
    def ActivationToken(self, i, token): pass
bus = dbus.SessionBus(); name = dbus.service.BusName(NAME, bus); Notifier(bus, '/' + NAME.replace('.', '/')); GLib.MainLoop().run()
