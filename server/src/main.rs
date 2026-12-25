//! Nivium's sync server: keeps what the browsers of one person share, and can read none of it. They encrypt
//! everything before it leaves them (`ui/src/sync/` in the browser's source).
//!
//! What it knows: how many computers' tabs there are, how large each part is, and when it changed.
//! docs/SYNC.md says how to run it; the protocol is at `routes`.

mod store;
mod web;

use std::net::SocketAddr;
use std::path::PathBuf;

const USAGE: &str = "\
Nivium's sync server.

  nivium-sync [--data FOLDER] [--listen ADDRESS:PORT] [--most NUMBER]
  nivium-sync password [--data FOLDER]

  --data     where everything is kept (default: $STATE_DIRECTORY, else ./nivium-sync-data)
  --listen   default 127.0.0.1:8377, this computer only: put a web server with HTTPS in front
  --most     how many people may use it (default 10)
  password   shows the server's password, which the first browser of each person needs
";

struct Options {
    data: PathBuf,
    listen: SocketAddr,
    most: usize,
    password: bool,
}

fn options(mut args: impl Iterator<Item = String>) -> Result<Options, String> {
    let data = std::env::var_os("STATE_DIRECTORY").map_or_else(|| "nivium-sync-data".into(), PathBuf::from);
    let mut o = Options { data, listen: ([127, 0, 0, 1], 8377).into(), most: 10, password: false };
    while let Some(arg) = args.next() {
        let mut value = || args.next().ok_or(format!("{arg} needs a value"));
        match arg.as_str() {
            "password" => o.password = true,
            "--data" => o.data = value()?.into(),
            "--listen" => o.listen = value()?.parse().map_err(|_| "--listen needs an address and a port, like 127.0.0.1:8377")?,
            "--most" => o.most = value()?.parse().map_err(|_| "--most needs a number")?,
            _ => return Err(format!("what is {arg}?")),
        }
    }
    Ok(o)
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|a| a == "--help" || a == "-h") {
        return print!("{USAGE}");
    }
    let o = options(args.into_iter()).unwrap_or_else(|why| {
        eprint!("{why}\n\n{USAGE}");
        std::process::exit(64)
    });
    let fail = |what: &str, e: std::io::Error| -> ! {
        eprintln!("{what}: {e}");
        std::process::exit(1)
    };
    let (store, new) = store::Store::open(&o.data, o.most).unwrap_or_else(|e| fail(&format!("cannot use {}", o.data.display()), e));
    if o.password {
        return println!("{}", store.password());
    }
    if new {
        println!("The server's password, for the first browser of each person: {}", store.password());
    }
    let runtime = tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build().unwrap_or_else(|e| fail("cannot start", e));
    runtime.block_on(async {
        let listener = tokio::net::TcpListener::bind(o.listen).await.unwrap_or_else(|e| fail(&format!("cannot listen on {}", o.listen), e));
        println!("listening on {}", o.listen);
        web::serve(listener, store, web::end()).await;
    });
}
