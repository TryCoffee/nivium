# A site whose certificate nobody vouches for: https on a free port, which goes into PORTFILE; pages asked for and visitors that
# turned away go into LOG. usage: tls.py FOLDER LOG PORTFILE (FOLDER: for the certificate, made anew)
import http.server, os, ssl, subprocess, sys
folder, log, port = sys.argv[1], open(sys.argv[2], 'a', buffering=1), sys.argv[3]
key, own = (os.path.join(folder, n) for n in ('tls-key.pem', 'tls-own.pem'))
subprocess.run(['openssl', 'req', '-x509', '-newkey', 'rsa:2048', '-nodes', '-keyout', key, '-out', own, '-days', '2', '-subj', '/CN=sub.news.localhost', '-addext', 'subjectAltName=DNS:sub.news.localhost'], check=True, stderr=subprocess.DEVNULL)
class H(http.server.BaseHTTPRequestHandler):
    def do_GET(s):
        if s.path != '/favicon.ico': log.write(f'tls page {s.path}\n')
        b = b'<title>behind it</title><p>behind the warning'; s.send_response(200); s.send_header('Content-Type', 'text/html'); s.send_header('Content-Length', str(len(b))); s.end_headers(); s.wfile.write(b)
    def handle(s):
        try: s.connection.do_handshake(); super().handle()
        except OSError: log.write('tls turned away\n')
    def log_message(s, *a): pass
class Server(http.server.ThreadingHTTPServer):
    def get_request(s):
        c, a = super().get_request(); return context.wrap_socket(c, server_side=True, do_handshake_on_connect=False), a
    def handle_error(s, *a): pass
context = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER); context.load_cert_chain(own, key)
server = Server(('127.0.0.1', 0), H)
open(port, 'w').write(str(server.server_port)); server.serve_forever()
