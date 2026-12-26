# A stand-in for the desktop's dialogs (its portal), on a test desktop's own bus. Printing: agrees at once, on A5 across, and
# keeps what it is given as FOLDER/1.pdf, 2.pdf ... Choosing files: always FOLDER/chosen; saving: under the name suggested, in FOLDER. usage: portal.py FOLDER [refuse]
import os, sys
import dbus, dbus.service, dbus.mainloop.glib
from gi.repository import GLib
if os.environ.get('LATENCY_BENCH') is None or os.environ['LATENCY_BENCH'] != os.environ.get('XDG_RUNTIME_DIR'): sys.exit('refusing: this is not a test desktop')
NAME = 'org.freedesktop.portal.Desktop'; PATH = '/org/freedesktop/portal/desktop'; PRINT = 'org.freedesktop.portal.Print'
dbus.mainloop.glib.DBusGMainLoop(set_as_default=True)
class Request(dbus.service.Object):
    @dbus.service.signal('org.freedesktop.portal.Request', signature='ua{sv}')
    def Response(self, code, results): pass
class Portal(dbus.service.Object):
    count = 0
    def answer(self, sender, options, code, results):
        path = f"{PATH}/request/{sender[1:].replace('.', '_')}/{options['handle_token']}"; request = Request(bus, path)
        def later(): request.Response(code, dbus.Dictionary(results, signature='sv')); request.remove_from_connection(); return False
        GLib.timeout_add(300, later); return dbus.ObjectPath(path)
    @dbus.service.method(PRINT, in_signature='ssa{sv}a{sv}a{sv}', out_signature='o', sender_keyword='sender')
    def PreparePrint(self, parent, title, settings, page, options, sender):
        if 'refuse' in sys.argv: return self.answer(sender, options, 1, {})
        page = dbus.Dictionary({'Width': 148.0, 'Height': 210.0, 'Orientation': 'landscape', 'MarginLeft': 20.0}, signature='sv')
        return self.answer(sender, options, 0, {'settings': dbus.Dictionary({}, signature='sv'), 'page-setup': page, 'token': dbus.UInt32(7)})
    @dbus.service.method(PRINT, in_signature='ssha{sv}', out_signature='o', sender_keyword='sender')
    def Print(self, parent, title, file, options, sender):
        self.count += 1; fd = file.take()
        with os.fdopen(fd, 'rb') as f, open(f'{sys.argv[1]}/{self.count}.pdf', 'wb') as to: to.write(f.read())
        with open(f'{sys.argv[1]}/printed', 'a') as f: f.write(f"{title}: {options.get('token')}\n")
        return self.answer(sender, options, 0, {})
    @dbus.service.method('org.freedesktop.portal.FileChooser', in_signature='ssa{sv}', out_signature='o', sender_keyword='sender')
    def OpenFile(self, parent, title, options, sender):
        return self.answer(sender, options, 0, {'uris': dbus.Array([f'file://{sys.argv[1]}/chosen'], signature='s')})
    @dbus.service.method('org.freedesktop.portal.FileChooser', in_signature='ssa{sv}', out_signature='o', sender_keyword='sender')
    def SaveFile(self, parent, title, options, sender):
        if 'refuse' in sys.argv: return self.answer(sender, options, 1, {})
        from urllib.parse import quote
        return self.answer(sender, options, 0, {'uris': dbus.Array(['file://' + quote(f"{sys.argv[1]}/{options['current_name']}")], signature='s')})
    @dbus.service.method('org.freedesktop.DBus.Properties', in_signature='ss', out_signature='v')
    def Get(self, interface, name): return dbus.UInt32(4)
    @dbus.service.method('org.freedesktop.DBus.Properties', in_signature='s', out_signature='a{sv}')
    def GetAll(self, interface): return {'version': dbus.UInt32(4)}
bus = dbus.SessionBus(); name = dbus.service.BusName(NAME, bus); Portal(bus, PATH); GLib.MainLoop().run()
