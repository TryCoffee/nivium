# Stand-in for xdg-desktop-portal's file chooser and the notification daemon, on the test's bus only.
import dbus, dbus.service, dbus.mainloop.glib, sys, urllib.parse
from gi.repository import GLib
S=sys.argv[1]; log=open(S+'/portal.log','a',buffering=1)
dbus.mainloop.glib.DBusGMainLoop(set_as_default=True); bus=dbus.SessionBus()
class Req(dbus.service.Object):
    @dbus.service.signal('org.freedesktop.portal.Request',signature='ua{sv}')
    def Response(self,code,results): pass
class P(dbus.service.Object):
    def answer(self,sender,opts,paths):
        path='/org/freedesktop/portal/desktop/request/%s/%s'%(sender[1:].replace('.','_'),opts['handle_token'])
        r=Req(bus,path)
        def go():
            if paths is None: r.Response(dbus.UInt32(1),dbus.Dictionary({},signature='sv'))
            else: r.Response(dbus.UInt32(0),dbus.Dictionary({'uris':dbus.Array(['file://'+urllib.parse.quote(p) for p in paths],signature='s')},signature='sv'))
            r.remove_from_connection(); return False
        GLib.timeout_add(400,go); return dbus.ObjectPath(path)
    def note(self,kind,parent,title,o):
        f=[(str(n),[(int(k),str(v)) for k,v in l]) for n,l in o.get('filters',[])]
        cf=bytes(o['current_folder']).decode().rstrip('\0') if 'current_folder' in o else None
        log.write(f"{kind} parent={parent[:12]}({len(parent)}) title={title!r} multiple={bool(o.get('multiple',0))} dir={bool(o.get('directory',0))} name={o.get('current_name')} folder={cf and cf[-12:]} filters={f}\n")
    @dbus.service.method('org.freedesktop.portal.FileChooser',in_signature='ssa{sv}',out_signature='o',sender_keyword='s')
    def OpenFile(self,parent,title,o,s=None):
        self.note('OpenFile',parent,title,o)
        if 'cancel' in title: return self.answer(s,o,None)
        if o.get('directory'): return self.answer(s,o,[S+'/up/dir'])
        return self.answer(s,o,[S+'/up/a b.txt',S+'/up/ź.pdf'] if o.get('multiple') else [S+'/up/a b.txt'])
    @dbus.service.method('org.freedesktop.portal.FileChooser',in_signature='ssa{sv}',out_signature='o',sender_keyword='s')
    def SaveFile(self,parent,title,o,s=None):
        self.note('SaveFile',parent,title,o); return self.answer(s,o,[S+'/up/saved.txt'])
    @dbus.service.method('org.freedesktop.DBus.Properties',in_signature='ss',out_signature='v')
    def Get(self,i,p): return dbus.UInt32(4)
    @dbus.service.method('org.freedesktop.DBus.Properties',in_signature='s',out_signature='a{sv}')
    def GetAll(self,i): return {'version':dbus.UInt32(4)}
class N(dbus.service.Object):
    @dbus.service.method('org.freedesktop.Notifications',in_signature='susssasa{sv}i',out_signature='u')
    def Notify(self,app,rid,icon,summary,body,actions,hints,t): log.write(f'Notify app={app!r} {summary!r} {body!r}\n'); return dbus.UInt32(7)
    @dbus.service.method('org.freedesktop.Notifications',out_signature='as')
    def GetCapabilities(self): return ['body','actions']
    @dbus.service.method('org.freedesktop.Notifications',out_signature='ssss')
    def GetServerInformation(self): return ('fake','x','1','1.2')
a=dbus.service.BusName('org.freedesktop.portal.Desktop',bus); b=dbus.service.BusName('org.freedesktop.Notifications',bus)
p=P(bus,'/org/freedesktop/portal/desktop'); n=N(bus,'/org/freedesktop/Notifications'); log.write('ready\n'); GLib.MainLoop().run()
