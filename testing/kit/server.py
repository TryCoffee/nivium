# Serves the test pages on 127.0.0.1:8123 and logs what they report. usage: server.py PAGES LOG
import http.server,sys,os
os.chdir(sys.argv[1]); log=open(sys.argv[2],'a',buffering=1)
class H(http.server.SimpleHTTPRequestHandler):
    def do_GET(s):
        if s.path=='/redir': s.send_response(302); s.send_header('Location','https://www.google-analytics.com/analytics.js?r'); s.end_headers(); return
        if s.path.startswith('/ck'):   # what cookies come with a request, and one set by the server
            log.write(f"server got {s.path[3:]}={s.headers.get('Cookie') or 'none'}\n")
            s.send_response(200); s.send_header('Content-Type','text/javascript'); s.send_header('Cache-Control','no-store'); s.send_header('Set-Cookie','http=1; Max-Age=999; Path=/'); s.send_header('Set-Cookie','marked=1; Max-Age=999; Path=/; SameSite=None; Secure'); s.send_header('Content-Length','0'); s.end_headers(); return
        if s.path.startswith('/wait/'):   # a picture that takes this many milliseconds
            import time; time.sleep(int(s.path[6:])/1000); b=b'<svg xmlns="http://www.w3.org/2000/svg" width="80" height="80"><rect width="80" height="80" fill="teal"/></svg>'
            s.send_response(200); s.send_header('Content-Type','image/svg+xml'); s.send_header('Cache-Control','no-store'); s.send_header('Content-Length',str(len(b))); s.end_headers(); s.wfile.write(b); return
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
        super().do_GET()
    def do_POST(s):
        log.write(s.rfile.read(int(s.headers['Content-Length'])).decode()+'\n'); s.send_response(204); s.end_headers()
    def log_message(s,*a): pass
http.server.ThreadingHTTPServer(('127.0.0.1',8123),H).serve_forever()
