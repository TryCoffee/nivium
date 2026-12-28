# Sync

Nivium can keep your bookmarks, history, settings and open tabs the same on all your computers. It does that over a server of your
own: there is no account, and no server of ours. Until you set one up, sync is off and the browser contacts nobody for it.

## What the server sees

Everything is encrypted on your computer (XChaCha20-Poly1305), with a key that never leaves your computers. The server
keeps sealed parts. It knows how many computers you have, roughly how large each part is, when it changed, and the address
it came from. It cannot read a bookmark, a page you visited, a setting or a tab, and cannot change one unnoticed.

| Synced | Stays on each computer |
| --- | --- |
| Bookmarks and their folders | Passwords, cookies, logins |
| History of the last two years | Addresses of files on the computer |
| Settings, site rules, filter lists | What suits one screen: compact, glass, zoom, widths, the start page's picture |
| Open tabs, for the others to see | Extensions, and private tabs |

Passwords are not synced yet.

You choose which of them to sync in Settings > Sync, on each computer. **History** came later than the others: if you
have synced before, switch it on there yourself.

## Run a server

It is one small program: a few MB of memory, no database. A Raspberry Pi, a NAS or the smallest rented server will do.

### With Docker

```sh
curl -O https://raw.githubusercontent.com/TryCoffee/nivium/master/server/compose.yaml
docker compose up -d
docker compose exec sync /nivium-sync password --data /data
```

The last line shows the **server password**. The first browser of each person needs it, so that strangers cannot use your
server.

### Without Docker

The program is attached to each [release](https://github.com/TryCoffee/nivium/releases/latest), for PCs (`x86_64`) and
for ARM (`aarch64`: Raspberry Pi, many NAS). It needs nothing else and runs on any Linux:

```sh
cpu=$(uname -m)
curl -fLO https://github.com/TryCoffee/nivium/releases/latest/download/nivium-sync-linux-$cpu
curl -fLO https://raw.githubusercontent.com/TryCoffee/nivium/master/server/nivium-sync.service
sudo install -m 755 nivium-sync-linux-$cpu /usr/local/bin/nivium-sync
sudo install -m 644 nivium-sync.service /etc/systemd/system/
sudo systemctl enable --now nivium-sync
sudo nivium-sync password --data /var/lib/nivium-sync
```

From the source: `cargo build --release` in [`server/`](../server).

### HTTPS

Over the internet the browser insists on HTTPS. Put any web server in front. With [Caddy](https://caddyserver.com), which
gets the certificate by itself:

```
sync.example.org {
    reverse_proxy 127.0.0.1:8377
}
```

With nginx, in a `server` that has a certificate:

```nginx
location / {
    proxy_pass http://127.0.0.1:8377;
    proxy_http_version 1.1;
    client_max_body_size 9m;
    proxy_read_timeout 75s;
    access_log off;
}
```

It may also live in a folder of a site you have (`https://example.org/nivium/`): let the web server take the folder off
the address (`location /nivium/ { proxy_pass http://127.0.0.1:8377/; ... }`).

In your own network it works without HTTPS: let the server listen there (`--listen 0.0.0.0:8377`, or `"8377:8377"` in
`compose.yaml`) and use its address, like `192.168.1.20:8377`. Your computers then sync while they are at home.

## Set up the browsers

1. On the first computer: Settings > Sync. Type the server's address and the server password, press **Set up**.
2. There, under "Add a computer", press **Show the code**, and copy it.
3. On the other computer: Settings > Sync, paste the code, press **Join**.

**The code is the key.** Whoever has it can read and change all that you sync. Send it to yourself in a way you trust, and
keep it nowhere. The server password is not enough to read anything.

A computer that joins gets the settings of the others. Bookmarks and history of both are put together; nothing is deleted.

## History

- A page you visit is on the other computers after about a minute, or once they run again.
- **What you clear is cleared everywhere.** "Clear all history" asks once more, then empties the history of all computers
  that sync it. Removing one page removes it from all of them too. A computer that is switched off does it when it is next
  on. The server is not told which page that was, and your computers keep only a fingerprint (a hash) of its address.
- A computer that clears its data on exit neither sends its history nor gets the others'.
- If you switch History off on one computer, it keeps what it has, and the others do, too.

## Good to know

- **The server is gone, or its data is.** Your browsers keep everything. Set up a new one and start again.
- **A computer was stolen.** It has the code. On another one: Settings > Sync, "Delete everything from the server", then set
  up sync again. That makes a new code.
- **Backups** are not needed for the browsers' sake. To keep one, copy the data folder. An old copy put back does no harm:
  the browsers bring it up to date.
- **More people** can use one server. Each sets up their own first computer, and none sees anything of the others. `--most`
  sets how many (default 10).
- **Limits**: 8 MB for each part and 128 MB for each person. Bookmarks take about 200 bytes each, pages in the
  history about 260.

The protocol is described at the top of [`server/src/web.rs`](../server/src/web.rs), the encryption in
[`ui/src/sync/code.rs`](../ui/src/sync/code.rs), and how changes are brought together in
[`ui/src/sync/merge.rs`](../ui/src/sync/merge.rs) and, for the history,
[`ui/src/sync/history.rs`](../ui/src/sync/history.rs).
