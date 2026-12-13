//! Single-host temporary storage. Only the TLS proxy is exposed publicly.
mod store;
use axum::{
    body::{to_bytes, Body},
    extract::{ConnectInfo, Path, Request, State},
    http::{header, HeaderMap, Method, StatusCode as Code},
    middleware::{self, Next},
    response::{Html, IntoResponse, Response},
    routing::{get, post},
    Json, Router,
};
use scratchpad_core::sharing::{valid_task, MAX_BYTES, MAX_TTL};
use std::{
    collections::HashMap,
    net::{IpAddr, SocketAddr},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use store::{Access, Store};

#[derive(Default)]
struct Limits {
    clients: HashMap<IpAddr, (u32, u32)>,
    minute: Option<Instant>,
    requests: u32,
    creates: u32,
}
impl Limits {
    fn allow(&mut self, ip: IpAddr, create: bool) -> bool {
        if self.minute.get_or_insert_with(Instant::now).elapsed() >= Duration::from_secs(60) {
            *self = Self {
                minute: Some(Instant::now()),
                ..Default::default()
            };
        }
        if self.requests >= 1800 || (create && self.creates >= 80) {
            return false;
        }
        let (reads, writes) = self.clients.entry(ip).or_default();
        if *reads >= 180 || (create && *writes >= 12) {
            return false;
        }
        self.requests += 1;
        *reads += 1;
        if create {
            self.creates += 1;
            *writes += 1;
        }
        true
    }
}
struct Shared {
    store: Store,
    proxy: Option<IpAddr>,
    limits: Mutex<Limits>,
    slots: Arc<tokio::sync::Semaphore>,
}
type App = Arc<Shared>;
type Result<T> = std::result::Result<T, Code>;

async fn headers(req: Request, next: Next) -> Response {
    let mut res = next.run(req).await;
    for (name,value) in [
        ("strict-transport-security","max-age=31536000"),
        ("cache-control","private, no-store"),
        ("referrer-policy","no-referrer"),
        ("x-content-type-options","nosniff"),
        ("x-robots-tag","noindex, nofollow, noarchive"),
        ("content-security-policy","default-src 'none'; frame-ancestors 'none'; script-src 'self'; connect-src 'self'; base-uri 'none'; style-src 'unsafe-inline'; form-action 'none'"),
    ] {res.headers_mut().insert(name,value.parse().unwrap());}
    res
}
fn admit(
    app: &App,
    peer: SocketAddr,
    h: &HeaderMap,
    create: bool,
) -> Result<tokio::sync::OwnedSemaphorePermit> {
    let ip = if app.proxy == Some(peer.ip()) {
        h.get("x-forwarded-for")
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.parse().ok())
            .unwrap_or(peer.ip())
    } else {
        peer.ip()
    };
    if !app.limits.lock().unwrap().allow(ip, create) {
        return Err(Code::TOO_MANY_REQUESTS);
    }
    app.slots
        .clone()
        .try_acquire_owned()
        .map_err(|_| Code::SERVICE_UNAVAILABLE)
}
async fn document(body: Body) -> Result<String> {
    let data = tokio::time::timeout(Duration::from_secs(12), to_bytes(body, MAX_BYTES))
        .await
        .map_err(|_| Code::REQUEST_TIMEOUT)?
        .map_err(|_| Code::PAYLOAD_TOO_LARGE)?;
    String::from_utf8(data.to_vec()).map_err(|_| Code::BAD_REQUEST)
}

async fn create(
    State(app): State<App>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    req: Request,
) -> Result<Response> {
    let permit = admit(&app, peer, req.headers(), true)?;
    let ttl = match req.headers().get("x-scratchpad-ttl") {
        Some(v) => v
            .to_str()
            .ok()
            .and_then(|s| s.parse::<u64>().ok())
            .filter(|v| (1..=MAX_TTL).contains(v))
            .ok_or(Code::BAD_REQUEST)?,
        None => 86400,
    };
    let text = document(req.into_body()).await?;
    let result = tokio::task::spawn_blocking(move || {
        let _permit = permit;
        app.store.create(text, ttl)
    })
    .await
    .map_err(|_| Code::INTERNAL_SERVER_ERROR)??;
    Ok((Code::CREATED, Json(result)).into_response())
}
async fn pad(
    State(app): State<App>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    Path((id, name)): Path<(String, String)>,
    req: Request,
) -> Result<Response> {
    let permit = admit(&app, peer, req.headers(), false)?;
    if !name.strip_suffix(".md").is_some_and(valid_task) {
        return Err(Code::NOT_FOUND);
    }
    // Always return the same viewer for browser navigation, even after expiry.
    // The fragment never reaches the proxy. The viewer fetches with a bearer.
    if req.method() == Method::GET
        && !req.headers().contains_key(header::AUTHORIZATION)
        && req
            .headers()
            .get(header::ACCEPT)
            .and_then(|v| v.to_str().ok())
            .is_some_and(|s| s.contains("text/html"))
    {
        return Ok(Html(include_str!("../index.html")).into_response());
    }
    let token = req
        .headers()
        .get(header::AUTHORIZATION)
        .and_then(|s| s.to_str().ok())
        .and_then(|s| s.strip_prefix("Bearer "))
        .ok_or(Code::NOT_FOUND)?;
    let access = Access::from_token(token, &id)?;
    let expected = req
        .headers()
        .get(header::IF_MATCH)
        .and_then(|v| v.to_str().ok())
        .map(String::from);
    let method = req.method().clone();
    let text = if method == Method::PUT {
        document(req.into_body()).await?
    } else {
        String::new()
    };
    tokio::task::spawn_blocking(move || {
        let _permit = permit;
        match method {
            Method::GET | Method::HEAD => {
                let pad = app.store.get(&access, &name)?;
                Ok((
                    [
                        (
                            header::CONTENT_TYPE,
                            "text/markdown; charset=utf-8".to_owned(),
                        ),
                        (header::ETAG, pad.etag),
                        (
                            header::HeaderName::from_static("x-scratchpad-expires"),
                            pad.expires.to_string(),
                        ),
                        (
                            header::CONTENT_DISPOSITION,
                            format!("attachment; filename=\"{name}\""),
                        ),
                    ],
                    pad.text,
                )
                    .into_response())
            }
            Method::PUT => {
                let tag = app.store.update(&access, &name, expected, text)?;
                Ok((Code::NO_CONTENT, [(header::ETAG, tag)]).into_response())
            }
            Method::DELETE => {
                app.store.close(&access, &name)?;
                Ok(Code::NO_CONTENT.into_response())
            }
            _ => Err(Code::METHOD_NOT_ALLOWED),
        }
    })
    .await
    .map_err(|_| Code::INTERNAL_SERVER_ERROR)?
}

#[tokio::main(worker_threads = 2)]
async fn main() {
    let dir = std::env::var_os("SCRATCHPAD_DATA")
        .expect("set SCRATCHPAD_DATA to a dedicated private directory");
    let store = Store(dir.into());
    store.sweep().expect("private store must be writable");
    let proxy = std::env::var("SCRATCHPAD_PROXY")
        .ok()
        .map(|s| s.parse().expect("trusted proxy IP"));
    let app = Arc::new(Shared {
        store,
        proxy,
        limits: Mutex::default(),
        slots: Arc::new(tokio::sync::Semaphore::new(8)),
    });
    let cleaner = app.clone();
    std::thread::spawn(move || loop {
        std::thread::sleep(Duration::from_secs(60));
        if cleaner.store.sweep().is_err() {
            eprintln!("scratchpad cleanup failed");
        }
    });
    let router = Router::new()
        .route("/", get(|| async { Html(include_str!("../index.html")) }))
        .route(
            "/view.js",
            get(|| async {
                (
                    [(header::CONTENT_TYPE, "text/javascript")],
                    include_str!("../view.js"),
                )
            }),
        )
        .route("/healthz", get(|| async { "ok\n" }))
        .route("/v1/pads", post(create))
        .route("/v1/pads/{id}/{name}", get(pad).put(pad).delete(pad))
        .layer(middleware::from_fn(headers))
        .with_state(app);
    let bind = std::env::var("SCRATCHPAD_BIND").unwrap_or_else(|_| "127.0.0.1:8787".into());
    let listener = tokio::net::TcpListener::bind(bind).await.expect("listen");
    println!("listening {}", listener.local_addr().unwrap());
    axum::serve(
        listener,
        router.into_make_service_with_connect_info::<SocketAddr>(),
    )
    .await
    .unwrap();
}
