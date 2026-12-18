# A made-up profile of another browser, for import.sh. Nothing in it comes from a real one.
#   otherbrowser.py make FOLDER PORT [whole]   writes it (Bookmarks, History, Login Data) and stays, as that browser running: part of
#       the data is only in the databases' -wal files, and FOLDER.ready appears. whole: without the password that nothing can open. When FOLDER.more does, it visits one page again.
#   otherbrowser.py key [wrong]   puts its key (or one that does not fit) into the keyring of this (private!) bus
import hashlib, json, os, sqlite3, subprocess, sys, time
SECRET = b'dGhlIGtleSBvZiBhIHRlc3Q='
T = 13_411_699_200_000_000   # 2026-01-01 00:00:00 UTC, in microseconds since 1601
def sealed(text, version=b'v11', secret=SECRET):
    key = hashlib.pbkdf2_hmac('sha1', secret, b'saltysalt', 1, 16).hex()
    return version + subprocess.run(['openssl', 'enc', '-aes-128-cbc', '-K', key, '-iv', '20' * 16], input=text.encode(), capture_output=True, check=True).stdout
def bookmark(url, name): return {'type': 'url', 'name': name, 'url': url, 'date_added': str(T), 'guid': name}
def folder(name, *children): return {'type': 'folder', 'name': name, 'children': children, 'date_added': str(T)}
def make(path, port, whole):
    os.makedirs(path)
    bar = folder('Bookmarks bar', bookmark('https://one.example/', 'One'), folder('Work', bookmark('https://two.example/', 'Two'),
        folder('Inner', bookmark('https://three.example/ż', 'Three żółć'), bookmark('https://one.example/', 'One again'), bookmark('javascript:alert(1)', 'a script'))))
    roots = {'bookmark_bar': bar, 'other': folder('Other', bookmark('https://ours.example/', 'Theirs')), 'synced': folder('Mobile', bookmark('http://four.example/', 'Four'))}
    with open(path + '/Bookmarks', 'w') as f: json.dump({'checksum': '', 'roots': roots, 'version': 1}, f)

    def database(name, tables, rows, late):
        db = sqlite3.connect(f'{path}/{name}', isolation_level=None)
        db.executescript(tables)
        for sql, values in rows: db.execute(sql, values)
        # From here on as the running browser does it: changes go to the -wal file.
        db.executescript('PRAGMA locking_mode=EXCLUSIVE; PRAGMA journal_mode=WAL; PRAGMA wal_autocheckpoint=0;')
        for sql, values in late: db.execute(sql, values)
        return db
    def page(id, url, title, visits, last, hidden=0):
        return [('INSERT INTO urls VALUES (?,?,?,?,0,?,?)', (id, url, title, visits, last, hidden))] + [('INSERT INTO visits (url, visit_time) VALUES (?,?)', (id, last - i * 60_000_000)) for i in range(visits)]
    history = database('History', '''CREATE TABLE urls(id INTEGER PRIMARY KEY AUTOINCREMENT,url LONGVARCHAR,title LONGVARCHAR,visit_count INTEGER DEFAULT 0 NOT NULL,typed_count INTEGER DEFAULT 0 NOT NULL,last_visit_time INTEGER NOT NULL,hidden INTEGER DEFAULT 0 NOT NULL);
        CREATE TABLE visits(id INTEGER PRIMARY KEY AUTOINCREMENT,url INTEGER NOT NULL,visit_time INTEGER NOT NULL,from_visit INTEGER,transition INTEGER DEFAULT 0 NOT NULL,visit_duration INTEGER DEFAULT 0 NOT NULL);''',
        [('BEGIN', ()), *page(1, 'https://old.example/', 'Theirs, later', 5, T), *page(2, 'https://new.example/', 'Theirs, earlier', 2, T - 10**12), *page(3, 'https://frame.example/', 'a frame', 1, T, 1), *page(4, 'chrome://settings/', 'Settings', 1, T),
         *(r for i in range(1200) for r in page(10 + i, f'https://many.example/{i}', f'Page {i}', 1, T - 10**9 * (i + 1))), ('COMMIT', ())],
        page(5, 'https://late.example/', 'Only in the log', 3, T + 10**9))
    columns = 'origin_url VARCHAR NOT NULL,action_url VARCHAR,username_element VARCHAR,username_value VARCHAR,password_element VARCHAR,password_value BLOB,submit_element VARCHAR,signon_realm VARCHAR NOT NULL,date_created INTEGER NOT NULL,blacklisted_by_user INTEGER NOT NULL,scheme INTEGER NOT NULL,password_type INTEGER,times_used INTEGER,form_data BLOB,display_name VARCHAR,icon_url VARCHAR,federation_url VARCHAR,skip_zero_click INTEGER,generation_upload_status INTEGER,possible_username_pairs BLOB,id INTEGER PRIMARY KEY AUTOINCREMENT,date_last_used INTEGER NOT NULL DEFAULT 0,moving_blocked_for BLOB,date_password_modified INTEGER NOT NULL DEFAULT 0'
    def login(origin, user, password, never=0, scheme=0):
        return ('INSERT INTO logins (origin_url,action_url,username_value,password_value,signon_realm,date_created,blacklisted_by_user,scheme,date_last_used) VALUES (?,?,?,?,?,?,?,?,?)',
            (origin + '/login.html', origin + '/welcome.html', user, password, origin + '/', T, never, scheme, T))
    at = lambda name: f'http://{name}.localhost:{port}'
    database.logins = database('Login Data', f'CREATE TABLE logins({columns}); CREATE TABLE meta(key LONGVARCHAR NOT NULL UNIQUE PRIMARY KEY, value LONGVARCHAR);',
        [login(at('eleven'), 'me@eleven.pl', sealed('zażółć 11!')), login(at('ten'), 'me@ten.pl', sealed('ten and old', b'v10', b'peanuts')), login(at('shop'), 'me@test.pl', sealed('theirs')),
         login(at('never'), '', b'', never=1), *([] if whole else [login(at('broken'), 'me@broken.pl', b'v11' + b'\x07' * 21)]), login(at('basic'), 'me@basic.pl', sealed('basic'), scheme=1), ('INSERT INTO logins (origin_url,username_value,password_value,signon_realm,date_created,blacklisted_by_user,scheme) VALUES (?,?,?,?,?,0,0)', ('android://abc@com.example/', 'me', sealed('app'), 'android://abc@com.example/', T))],
        [login(at('late'), 'me@late.pl', sealed('only in the log'))])
    return history
if __name__ != '__main__': pass   # wallet.py needs the key
elif sys.argv[1] == 'key':
    import dbus
    real = f'/run/user/{os.getuid()}/'
    if real in os.environ.get('DBUS_SESSION_BUS_ADDRESS', real): sys.exit('refusing: this is the real session bus')
    bus = dbus.SessionBus(); at = lambda path, face: dbus.Interface(bus.get_object('org.freedesktop.secrets', path), 'org.freedesktop.Secret.' + face)
    service = at('/org/freedesktop/secrets', 'Service'); _, session = service.OpenSession('plain', '')
    attributes = dbus.Dictionary({'xdg:schema': 'chrome_libsecret_os_crypt_password_v2', 'application': 'brave'}, signature='ss')
    at(service.ReadAlias('default'), 'Collection').CreateItem({'org.freedesktop.Secret.Item.Label': 'Brave Safe Storage', 'org.freedesktop.Secret.Item.Attributes': attributes},
        dbus.Struct((session, dbus.ByteArray(b''), dbus.ByteArray(b'd3Jvbmc=' if 'wrong' in sys.argv else SECRET), 'text/plain')), True)
else:
    path = sys.argv[2]; history = make(path, sys.argv[3], 'whole' in sys.argv); open(path + '.ready', 'w')
    while os.getppid() != 1:
        if os.path.exists(path + '.more'):
            history.execute('UPDATE urls SET visit_count = visit_count + 1, last_visit_time = ? WHERE id = 1', (T + 2 * 10**9,)); history.execute('INSERT INTO visits (url, visit_time) VALUES (1, ?)', (T + 2 * 10**9,))
            os.remove(path + '.more')
        time.sleep(.1)
