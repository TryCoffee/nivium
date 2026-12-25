//! The protocol, over HTTP/1.1. A web server in front adds HTTPS.

use crate::store::{No, PART, Store, Vault};
use axum::body::{Body, Bytes, to_bytes};
use axum::extract::{Path, Query, Request, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, put};
use std::sync::Arc;
use std::time::Duration;

/// How long somebody who waits for a change is kept waiting: web servers in front give up after 60 s.
const WAIT: Duration = Duration::from_secs(50);
/// How long a request may take to come in.
const SLOW: Duration = Duration::from_secs(60);
/// Connections at a time.
const MOST: usize = 500;

/// Every request but the first carries `Authorization: Bearer TOKEN`. VAULT is 32 hexadecimal digits; both are made
/// from the browsers' common secret, which never comes here.
///
/// - `GET /` says what this is.
/// - `PUT /v1/VAULT` with `Nivium-Password: ...` makes a vault.
/// - `GET /v1/VAULT` lists: `{"count": 7, "parts": {"bookmarks": 7, "settings": 3}}`. With `?after=7` the answer waits
///   until there is a change after the 7th, 50 s at most.
/// - `DELETE /v1/VAULT` deletes it.
/// - `GET /v1/VAULT/PART` gets a part; its version is the `ETag`.
/// - `PUT /v1/VAULT/PART` with `If-Match: "VERSION"` (`"0"`: there is none yet) puts the next version there, whose number
///   is the answer's `ETag`. If somebody else was faster: 412, with the version that is there now.
/// - `DELETE /v1/VAULT/PART`, the same way.
fn routes(store: Arc<Store>) -> axum::Router {
    axum::Router::new()
        .route("/", get(|| async { "This is a Nivium sync server. Its address goes into the browser: Settings > Sync.\n" }))
        .route("/v1/{vault}", put(create).get(list).delete(delete))
        .route("/v1/{vault}/{part}", get(read).put(write).delete(remove))
        .with_state(store)
}

impl IntoResponse for No {
    fn into_response(self) -> Response {
        let (status, text) = match self {
            No::Unknown => (StatusCode::UNAUTHORIZED, "unknown"),
            No::Password => (StatusCode::FORBIDDEN, "password"),
            No::Crowded => (StatusCode::FORBIDDEN, "crowded"),
            No::Changed(_) => (StatusCode::PRECONDITION_FAILED, "changed"),
            No::NotThere => (StatusCode::NOT_FOUND, "not there"),
            No::Full => (StatusCode::INSUFFICIENT_STORAGE, "full"),
            No::Disk => (StatusCode::INTERNAL_SERVER_ERROR, "disk"),
        };
        let mut answer = (status, text).into_response();
        if let No::Changed(version) = self {
            answer.headers_mut().insert(header::ETAG, tag(version));
        }
        answer
    }
}

fn tag(version: u64) -> axum::http::HeaderValue {
    format!("\"{version}\"").parse().expect("digits")
}

/// The version in `If-Match`.
fn seen(headers: &HeaderMap) -> Result<u64, Response> {
    let version = headers.get(header::IF_MATCH).and_then(|v| v.to_str().ok()?.trim_matches('"').parse().ok());
    version.ok_or_else(|| (StatusCode::PRECONDITION_REQUIRED, "If-Match is missing").into_response())
}

fn token(headers: &HeaderMap) -> &str {
    headers.get(header::AUTHORIZATION).and_then(|v| v.to_str().ok()?.strip_prefix("Bearer ")).unwrap_or_default()
}

/// Names become names of files.
fn vault_name(id: &str) -> bool {
    id.len() == 32 && id.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

fn part_name(name: &str) -> bool {
    (1..=64).contains(&name.len()) && !name.starts_with('.') && name.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'.' | b'-'))
}

/// Does something with a vault, away from those that serve: it is the disk's work.
async fn with<T: Send + 'static>(store: &Arc<Store>, id: &str, headers: &HeaderMap, act: impl FnOnce(&Vault) -> Result<T, No> + Send + 'static) -> Result<T, No> {
    if !vault_name(id) {
        return Err(No::Unknown);
    }
    let (store, id, token) = (store.clone(), id.to_owned(), token(headers).to_owned());
    tokio::task::spawn_blocking(move || act(&*store.vault(&id, &token)?)).await.map_err(|_| No::Disk)?
}

async fn create(State(store): State<Arc<Store>>, Path(id): Path<String>, headers: HeaderMap) -> Response {
    let token = token(&headers).to_owned();
    let password = headers.get("nivium-password").and_then(|v| v.to_str().ok()).unwrap_or_default().to_owned();
    if !vault_name(&id) || token.len() < 32 {
        return StatusCode::BAD_REQUEST.into_response();
    }
    let made = tokio::task::spawn_blocking(move || store.create(&id, &token, &password)).await.unwrap_or(Err(No::Disk));
    if made == Err(No::Password) {
        // Whoever tries many has to wait.
        tokio::time::sleep(Duration::from_secs(1)).await;
    }
    made.map_or_else(No::into_response, |()| StatusCode::CREATED.into_response())
}

#[derive(serde::Deserialize)]
struct After {
    after: Option<u64>,
}

async fn list(State(store): State<Arc<Store>>, Path(id): Path<String>, Query(After { after }): Query<After>, headers: HeaderMap) -> Result<Response, No> {
    let get = || with(&store, &id, &headers, |v| Ok((v.news(), v.list())));
    let (mut news, (count, _)) = get().await?;
    // Anything but the same count is news: after a backup came back, it may be lower.
    if after == Some(count) {
        let _ = tokio::time::timeout(WAIT, news.wait_for(|n| *n != count)).await;
    }
    drop(news);
    let (_, (count, parts)) = get().await?;
    let body = serde_json::json!({ "count": count, "parts": parts }).to_string();
    Ok(([(header::CONTENT_TYPE, "application/json"), (header::CACHE_CONTROL, "no-store")], body).into_response())
}

async fn delete(State(store): State<Arc<Store>>, Path(id): Path<String>, headers: HeaderMap) -> Result<StatusCode, No> {
    if !vault_name(&id) {
        return Err(No::Unknown);
    }
    let token = token(&headers).to_owned();
    tokio::task::spawn_blocking(move || store.delete(&id, &token)).await.map_err(|_| No::Disk)??;
    Ok(StatusCode::NO_CONTENT)
}

async fn read(State(store): State<Arc<Store>>, Path((id, part)): Path<(String, String)>, headers: HeaderMap) -> Result<Response, No> {
    if !part_name(&part) {
        return Err(No::NotThere);
    }
    let (version, data) = with(&store, &id, &headers, move |v| v.read(&part)).await?;
    let mut answer = Body::from(data).into_response();
    answer.headers_mut().extend([(header::ETAG, tag(version)), (header::CACHE_CONTROL, "no-store".parse().expect("a value"))]);
    Ok(answer)
}

async fn change(store: Arc<Store>, (id, part): (String, String), headers: HeaderMap, data: Option<Bytes>) -> Response {
    if !part_name(&part) {
        return StatusCode::BAD_REQUEST.into_response();
    }
    let seen = match seen(&headers) {
        Ok(version) => version,
        Err(answer) => return answer,
    };
    match with(&store, &id, &headers, move |v| v.write(&part, seen, data.as_deref())).await {
        Ok(version) => (StatusCode::NO_CONTENT, [(header::ETAG, tag(version))]).into_response(),
        Err(no) => no.into_response(),
    }
}

async fn write(State(store): State<Arc<Store>>, Path(place): Path<(String, String)>, headers: HeaderMap, request: Request) -> Response {
    // Nobody unknown may send megabytes.
    if let Err(no) = with(&store, &place.0, &headers, |_| Ok(())).await {
        return no.into_response();
    }
    match tokio::time::timeout(SLOW, to_bytes(request.into_body(), PART)).await {
        Ok(Ok(data)) => change(store, place, headers, Some(data)).await,
        Ok(Err(_)) => StatusCode::PAYLOAD_TOO_LARGE.into_response(),
        Err(_) => StatusCode::REQUEST_TIMEOUT.into_response(),
    }
}

async fn remove(State(store): State<Arc<Store>>, Path(place): Path<(String, String)>, headers: HeaderMap) -> Response {
    change(store, place, headers, None).await
}

/// Until the system wants it to end.
pub async fn end() {
    #[cfg(unix)]
    {
        let mut term = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()).expect("signals");
        tokio::select! { _ = term.recv() => {}, _ = tokio::signal::ctrl_c() => {} }
    }
    #[cfg(not(unix))]
    let _ = tokio::signal::ctrl_c().await;
}

pub async fn serve(listener: tokio::net::TcpListener, store: Store, end: impl Future<Output = ()>) {
    let service = hyper_util::service::TowerToHyperService::new(routes(Arc::new(store)));
    let room = Arc::new(tokio::sync::Semaphore::new(MOST));
    tokio::pin!(end);
    loop {
        let permit = room.clone().acquire_owned().await;
        let stream = tokio::select! {
            accepted = listener.accept() => match accepted {
                Ok((stream, _)) => stream,
                Err(_) => {
                    // Out of file handles, most likely: others have to go first.
                    tokio::time::sleep(Duration::from_millis(200)).await;
                    continue;
                }
            },
            // Every write is on the disk before it is answered: nothing to wait for.
            () = &mut end => return,
        };
        let service = service.clone();
        tokio::spawn(async move {
            let _permit = permit;
            let _ = hyper::server::conn::http1::Builder::new()
                .timer(hyper_util::rt::TokioTimer::new())
                .header_read_timeout(SLOW)
                .serve_connection(hyper_util::rt::TokioIo::new(stream), service)
                .await;
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    const TOKEN: &str = "0123456789abcdef0123456789abcdef";

    /// One request over a connection of its own: the status, the ETag's number and the body.
    async fn ask(port: u16, what: &str, headers: &str, body: &[u8]) -> (u16, Option<u64>, String) {
        let mut s = tokio::net::TcpStream::connect(("127.0.0.1", port)).await.unwrap();
        let head = format!("{what} HTTP/1.1\r\nHost: x\r\nConnection: close\r\nContent-Length: {}\r\n{headers}\r\n", body.len());
        s.write_all(head.as_bytes()).await.unwrap();
        // It may answer and close before all has come.
        let _ = s.write_all(body).await;
        let mut answer = vec![];
        let _ = s.read_to_end(&mut answer).await;
        let answer = String::from_utf8_lossy(&answer).into_owned();
        let (head, body) = answer.split_once("\r\n\r\n").unwrap_or((&answer, ""));
        let tag = head.lines().find_map(|l| l.to_lowercase().strip_prefix("etag: ")?.trim_matches('"').parse().ok());
        (head.split(' ').nth(1).and_then(|s| s.parse().ok()).unwrap_or(0), tag, body.to_owned())
    }

    #[tokio::test]
    async fn the_protocol() {
        let dir = std::env::temp_dir().join(format!("nivium-sync-web-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let (store, _) = Store::open(&dir, 5).unwrap();
        let password = store.password().to_owned();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        tokio::spawn(serve(listener, store, std::future::pending()));
        let me = format!("Authorization: Bearer {TOKEN}\r\n");
        let vault = format!("/v1/{}", "ab".repeat(16));
        let status = async |what: &str, headers: &str, body: &[u8]| ask(port, what, headers, body).await.0;

        assert!(ask(port, "GET /", "", b"").await.2.contains("Nivium sync server"));
        assert_eq!(status(&format!("GET {vault}"), &me, b"").await, 401);
        assert_eq!(status(&format!("PUT {vault}"), &format!("{me}Nivium-Password: no\r\n"), b"").await, 403);
        assert_eq!(status("PUT /v1/..%2f..%2fetc", &format!("{me}Nivium-Password: {password}\r\n"), b"").await, 400);
        assert_eq!(status(&format!("PUT {vault}"), &format!("{me}Nivium-Password: {password}\r\n"), b"").await, 201);
        assert_eq!(ask(port, &format!("GET {vault}"), &me, b"").await.2, r#"{"count":0,"parts":{}}"#);

        let part = format!("{vault}/bookmarks");
        let with = |version: u64| format!("{me}If-Match: \"{version}\"\r\n");
        assert_eq!(status(&format!("GET {part}"), &me, b"").await, 404);
        assert_eq!(status(&format!("PUT {part}"), &me, b"x").await, 428);
        let (code, tag, _) = ask(port, &format!("PUT {part}"), &with(0), b"one").await;
        let one = tag.unwrap();
        assert_eq!(code, 204);
        let (code, tag, _) = ask(port, &format!("PUT {part}"), &with(0), b"again").await;
        assert_eq!((code, tag), (412, Some(one)));
        assert_eq!(ask(port, &format!("GET {part}"), &me, b"").await, (200, Some(one), "one".into()));
        // Others get nothing, and cannot send anything large.
        let other = "Authorization: Bearer ffffffffffffffffffffffffffffffff\r\nIf-Match: \"1\"\r\n";
        for what in ["GET", "PUT", "DELETE"] {
            assert_eq!(status(&format!("{what} {part}"), other, b"x").await, 401);
        }
        assert_eq!(status(&format!("DELETE {vault}"), other, b"").await, 401);
        assert_eq!(status(&format!("PUT {part}"), &with(one), &vec![0; PART + 1]).await, 413);
        for bad in ["Bookmarks", ".hidden", "a%2Fb", "a@1", &"a".repeat(65)] {
            assert_eq!(status(&format!("PUT {vault}/{bad}"), &with(0), b"x").await, 400, "{bad}");
        }

        // Who waits hears at once.
        let since = Instant::now();
        let (what, head) = (format!("GET {vault}?after={one}"), me.clone());
        let waiting = tokio::spawn(async move { ask(port, &what, &head, b"").await.2 });
        tokio::time::sleep(Duration::from_millis(300)).await;
        assert!(!waiting.is_finished());
        let two = ask(port, &format!("PUT {part}"), &with(one), b"two").await.1.unwrap();
        assert_eq!(waiting.await.unwrap(), format!(r#"{{"count":{two},"parts":{{"bookmarks":{two}}}}}"#));
        assert!(since.elapsed() < Duration::from_secs(2));
        // Any other count than the present one is answered at once.
        for after in [0, one, two + 1] {
            assert_eq!(status(&format!("GET {vault}?after={after}"), &me, b"").await, 200);
        }
        assert!(since.elapsed() < Duration::from_secs(3));

        assert_eq!(status(&format!("DELETE {part}"), &with(one), b"").await, 412);
        assert_eq!(status(&format!("DELETE {part}"), &with(two), b"").await, 204);
        assert_eq!(status(&format!("DELETE {vault}"), &me, b"").await, 204);
        assert_eq!(status(&format!("GET {vault}"), &me, b"").await, 401);
        assert_eq!(std::fs::read_dir(dir.join("vaults")).unwrap().count(), 0);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
