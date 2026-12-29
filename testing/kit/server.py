# Serves the test pages on 127.0.0.1 and logs what they report. usage: server.py PAGES LOG [PORTFILE]
# With PORTFILE on a free port, written there; else on 8123. Pages say 8123 and get the real one.
import http.server,sys,os,json
os.chdir(sys.argv[1]); log,served=(open(sys.argv[2]+x,'a',buffering=1) for x in ('','.served'))   # .served: which pages were asked for
class H(http.server.SimpleHTTPRequestHandler):
    def do_GET(s):
        if s.path.partition('?')[0]=='/release':   # a release as GitHub's API describes it, for the update check (a build with fake-updates)
            # ?VERSION (9.9.9 without), or what must count for nothing: ?draft, ?pre, ?404, ?garbage. Each request goes into the .served log.
            v=s.path.partition('?')[2] or '9.9.9'; host=f'http://sub.news.localhost:{server.server_port}'; served.write(s.path+'\n')
            if v=='404': s.send_error(404); return
            b=b'<html>not what was asked</html>' if v=='garbage' else json.dumps({'tag_name':'v'+('9.9.9' if v in ('draft','pre') else v),'html_url':host+'/release.html','draft':v=='draft','prerelease':v=='pre','assets':[{'browser_download_url':host+'/Nivium.AppImage'}]}).encode()
            s.send_response(200); s.send_header('Content-Type','application/json'); s.send_header('Content-Length',str(len(b))); s.end_headers(); s.wfile.write(b); return
        if s.path.startswith('/files/'):   # a release's files (update.sh puts them in WORK/release), 10 MB a second, with a file NAME.slow 2; a file NAME.cut: half of it, then nothing more
            import time; p=os.path.join(os.path.dirname(sys.argv[2]),'release',os.path.basename(s.path)); served.write(s.path+'\n')
            if not os.path.exists(p): s.send_error(404); return
            b=open(p,'rb').read(); s.send_response(200); s.send_header('Content-Type','application/octet-stream'); s.send_header('Content-Length',str(len(b))); s.end_headers(); s.close_connection=True
            if os.path.exists(p+'.cut'): b=b[:len(b)//2]
            try:
                for i in range(0,len(b),1_000_000): s.wfile.write(b[i:i+1_000_000]); time.sleep(.5 if os.path.exists(p+'.slow') else .1)
            except OSError: served.write('stopped '+s.path+'\n')
            return
        if s.path.startswith('/ws?'):   # a WebSocket, open for a moment
            import base64,hashlib,time; log.write(f"server got socket {s.path[4:]}\n"); s.close_connection=True
            s.wfile.write(b'HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: '+base64.b64encode(hashlib.sha1((s.headers['Sec-WebSocket-Key']+'258EAFA5-E914-47DA-95CA-C5AB0DC85B11').encode()).digest())+b'\r\n\r\n'); time.sleep(1); return
        if s.path.startswith('/to?'): s.send_response(302); s.send_header('Location',s.path[4:]); s.send_header('Cache-Control','no-store'); s.end_headers(); return   # to another address
        if s.path.startswith('/nothing-here/'): log.write(f'server was asked for {s.path}\n'); s.send_error(404); return   # what must have been blocked
        if s.path.startswith('/gpc'):   # whether the wish not to be tracked comes with a request
            log.write(f"server got {s.path[1:]} header={s.headers.get('Sec-GPC') or 'none'}\n")
            s.send_response(200); s.send_header('Content-Type','text/plain'); s.send_header('Access-Control-Allow-Origin','*'); s.send_header('Cache-Control','no-store'); s.send_header('Content-Length','0'); s.end_headers(); return
        if s.path=='/redir': s.send_response(302); s.send_header('Location','https://www.google-analytics.com/analytics.js?r'); s.end_headers(); return
        if s.path.startswith('/ck'):   # what cookies come with a request, and one set by the server
            log.write(f"server got {s.path[3:]}={s.headers.get('Cookie') or 'none'}\n")
            s.send_response(200); s.send_header('Content-Type','text/javascript'); s.send_header('Cache-Control','no-store'); s.send_header('Set-Cookie','http=1; Max-Age=999; Path=/'); s.send_header('Set-Cookie','marked=1; Max-Age=999; Path=/; SameSite=None; Secure'); s.send_header('Content-Length','0'); s.end_headers(); return
        if s.path.startswith('/locked'):   # a login of the server's own kind: ada, opensesame
            import base64; given=s.headers.get('Authorization') or ''; right=given=='Basic '+base64.b64encode(b'ada:opensesame').decode()
            log.write(f"locked: {'right' if right else 'wrong' if given else 'nothing'}\n"); b=b'<!doctype html><title>'+(b'inside' if right else b'outside')+b'</title><p style="font:30px sans-serif">'+(b'inside' if right else b'outside')
            s.send_response(200 if right else 401); s.send_header('Content-Type','text/html'); s.send_header('Content-Length',str(len(b)))
            if not right: s.send_header('WWW-Authenticate','Basic realm="the attic"')
            s.end_headers(); s.wfile.write(b); return
        if s.path.startswith('/wait/'):   # a picture that takes this many milliseconds
            import time; time.sleep(int(s.path[6:])/1000); b=b'<svg xmlns="http://www.w3.org/2000/svg" width="80" height="80"><rect width="80" height="80" fill="teal"/></svg>'
            s.send_response(200); s.send_header('Content-Type','image/svg+xml'); s.send_header('Cache-Control','no-store'); s.send_header('Content-Length',str(len(b))); s.end_headers(); s.wfile.write(b); return
        if s.path=='/nothing': served.write(s.path+'\n'); s.send_response(204); s.end_headers(); return
        if s.path=='/hang':   # no answer for long
            import time; served.write(s.path+'\n'); time.sleep(25); return
        if s.path.startswith('/dl/'):
            k=s.path[4:]; n={'small':200000,'evil':10,'slow':40_000_000,'slow2':40_000_000,'cut':5_000_000,'nolen':300000,'raw':1234}[k]
            s.send_response(200); s.send_header('Content-Type','application/octet-stream')
            names={'small':'attachment; filename="report.pdf"','evil':'attachment; filename="../../.bashrc"','slow':'attachment; filename="big file.tar.gz"','slow2':'attachment; filename="second.iso"','cut':'attachment; filename="cut.zip"','nolen':'attachment; filename="stream.bin"'}
            if k in names: s.send_header('Content-Disposition',names[k])
            if k!='nolen': s.send_header('Content-Length',str(n))
            s.end_headers(); import time
            stop=n//2 if k=='cut' else n; step=1_000_000 if k.startswith('slow') else 100_000; sent=0
            while sent<stop:
                b=min(step,stop-sent); s.wfile.write(b'x'*b); sent+=b
                if k.startswith('slow'): time.sleep(.25)
            return
        if s.path.partition('?')[0].endswith('.html'):
            try: b=open(s.translate_path(s.path),'rb').read()
            except OSError: s.send_error(404); return
            served.write(s.path+'\n'); s.send_response(200); s.send_header('Content-Type','text/html'); s.send_header('Last-Modified',s.date_time_string(os.path.getmtime(s.translate_path(s.path))))
            b=b.replace(b':8123',b':%d'%server.server_port); s.send_header('Content-Length',str(len(b))); s.end_headers(); s.wfile.write(b); return
        super().do_GET()
    def do_OPTIONS(s): log.write(f'server was asked first for {s.path[1:]}\n'); s.send_response(204); s.end_headers()
    def do_POST(s):
        if s.path.partition('?')[0].endswith('.html'): s.rfile.read(int(s.headers['Content-Length'])); served.write('POST '); s.do_GET(); return
        log.write(s.rfile.read(int(s.headers['Content-Length'])).decode()+'\n'); s.send_response(204); s.end_headers()
    def log_message(s,*a): pass
server=http.server.ThreadingHTTPServer(('127.0.0.1',0 if len(sys.argv)>3 else 8123),H)
if len(sys.argv)>3: open(sys.argv[3],'w').write(str(server.server_port))
server.serve_forever()
