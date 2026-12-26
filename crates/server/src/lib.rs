//! Shared HTTP entry point for the browser, local clients and MCP.
mod api;
mod mcp;
#[cfg(test)]
mod tests;
mod upload;

use axum::{
    Extension, Json, Router,
    extract::{ConnectInfo, DefaultBodyLimit, Request, State},
    http::{HeaderMap, HeaderValue, StatusCode, header, uri::Authority},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::{get, patch, post},
};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use catalog::Catalog;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    collections::HashMap,
    fs::{self, File, OpenOptions},
    io::Write,
    net::{Ipv4Addr, SocketAddr, TcpListener},
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    thread::JoinHandle,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use subtle::ConstantTimeEq;
use tokio::sync::{Semaphore, oneshot};
use tower_http::timeout::RequestBodyTimeoutLayer;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub lan: bool,
    pub port: u16,
    pub grants: Vec<Grant>,
    pub upload: bool,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            lan: false,
            port: 49731,
            grants: vec![],
            upload: false,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Grant {
    pub id: String,
    pub label: String,
    pub hash: String,
    pub role: String,
    pub libraries: Vec<i64>,
}

fn secret() -> String {
    URL_SAFE_NO_PAD.encode(rand::random::<[u8; 32]>())
}

fn digest(token: &str) -> String {
    URL_SAFE_NO_PAD.encode(Sha256::digest(token.as_bytes()))
}

impl Grant {
    pub fn issue(label: String, role: String, libraries: Vec<i64>) -> (Self, String) {
        let token = format!("re_{}", secret());
        let grant = Self {
            id: URL_SAFE_NO_PAD.encode(rand::random::<[u8; 12]>()),
            label,
            hash: digest(&token),
            role,
            libraries,
        };
        (grant, token)
    }

    fn allows(&self, id: i64) -> bool {
        self.libraries.is_empty() || self.libraries.contains(&id)
    }

    // Empty queries mean all *granted* libraries, never an empty intersection.
    fn scope(&self, ids: &mut Vec<i64>) -> ApiResult<()> {
        if ids.is_empty() {
            ids.clone_from(&self.libraries);
        } else if ids.iter().any(|&id| !self.allows(id)) {
            return Err(FORBIDDEN);
        }
        Ok(())
    }

    fn can_edit(&self) -> bool {
        matches!(self.role.as_str(), "editor" | "agent")
    }
}

pub struct Server {
    port: u16,
    stop: Option<oneshot::Sender<()>>,
    worker: Option<JoinHandle<()>>,
}

impl Server {
    pub fn port(&self) -> u16 {
        self.port
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        if let Some(tx) = self.stop.take() {
            let _ = tx.send(());
        }
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

struct Session {
    grant: usize,
    expires: Instant,
}

struct Audit {
    dir: PathBuf,
    file: Option<File>,
}

impl Audit {
    fn open(dir: &Path) -> std::io::Result<File> {
        OpenOptions::new()
            .create(true)
            .append(true)
            .open(dir.join("access.jsonl"))
    }

    fn append(&mut self, event: Value) -> std::io::Result<()> {
        if self
            .file
            .as_ref()
            .is_some_and(|f| f.metadata().is_ok_and(|m| m.len() >= 4 * 1024 * 1024))
        {
            self.file.take();
            fs::rename(
                self.dir.join("access.jsonl"),
                self.dir.join("access.previous.jsonl"),
            )?;
        }
        if self.file.is_none() {
            self.file = Some(Self::open(&self.dir)?);
        }
        writeln!(self.file.as_mut().unwrap(), "{event}")
    }
}

struct Shared {
    catalog: Catalog,
    config: Config,
    port: u16,
    sessions: Mutex<HashMap<String, Session>>,
    audit: Mutex<Audit>,
    uploads: Arc<Semaphore>,
    thumbnails: Arc<Semaphore>,
    workers: Arc<Semaphore>,
}

impl Shared {
    fn token_index(&self, token: &str) -> Option<usize> {
        let hash = digest(token);
        self.config.grants.iter().position(|g| {
            matches!(g.role.as_str(), "viewer" | "editor" | "agent")
                && bool::from(g.hash.as_bytes().ct_eq(hash.as_bytes()))
        })
    }

    fn record(&self, grant: Option<usize>, peer: SocketAddr, event: &str, ids: &[i64]) {
        let time = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();
        let entry = json!({
            "time": time, "ip": peer.ip(), "event": event, "asset_ids": ids,
            "grant": grant.map(|i| &self.config.grants[i].id)
        });
        if let Err(err) = self
            .audit
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .append(entry)
        {
            eprintln!("Failed to append access audit: {err}");
        }
    }
}

#[derive(Clone)]
struct Client {
    shared: Arc<Shared>,
    index: usize,
    peer: SocketAddr,
}

impl Client {
    fn grant(&self) -> &Grant {
        &self.shared.config.grants[self.index]
    }

    fn can_upload(&self) -> bool {
        self.shared.config.upload && self.grant().role == "editor"
    }

    fn record(&self, event: &str, ids: &[i64]) {
        self.shared.record(Some(self.index), self.peer, event, ids);
    }

    async fn work<T, F>(self, f: F) -> ApiResult<T>
    where
        T: Send + 'static,
        F: FnOnce(&Self) -> ApiResult<T> + Send + 'static,
    {
        let permit = self
            .shared
            .workers
            .clone()
            .acquire_owned()
            .await
            .map_err(|_| INTERNAL)?;
        tokio::task::spawn_blocking(move || {
            let _guard = permit;
            f(&self)
        })
        .await
        .map_err(|_| INTERNAL)?
    }
}

#[derive(Clone, Copy, Debug)]
struct ApiError(StatusCode, &'static str);

type ApiResult<T> = Result<T, ApiError>;
const INVALID: ApiError = ApiError(StatusCode::BAD_REQUEST, "Invalid parameters");
const UNAUTHORIZED: ApiError =
    ApiError(StatusCode::UNAUTHORIZED, "Invalid token or expired session");
const FORBIDDEN: ApiError = ApiError(StatusCode::FORBIDDEN, "Access denied");
const MISSING: ApiError = ApiError(StatusCode::NOT_FOUND, "Asset unavailable");
const INTERNAL: ApiError = ApiError(StatusCode::INTERNAL_SERVER_ERROR, "Service error");

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        (self.0, Json(json!({"error": self.1}))).into_response()
    }
}

fn cookie(headers: &HeaderMap, port: u16) -> Option<&str> {
    let prefix = format!("re_session_{port}=");
    headers
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .flat_map(|v| v.split(';'))
        .find_map(|pair| pair.trim().strip_prefix(&prefix))
}

fn in_network(ip: Ipv4Addr, lan: bool) -> bool {
    ip.is_loopback() || (lan && (ip.is_private() || ip.is_link_local()))
}

fn check_origin(shared: &Shared, peer: SocketAddr, req: &Request) -> bool {
    let SocketAddr::V4(peer) = peer else {
        return false;
    };
    if !in_network(*peer.ip(), shared.config.lan) {
        return false;
    }
    let headers = req.headers();
    let Some(host) = headers.get(header::HOST).and_then(|v| v.to_str().ok()) else {
        return false;
    };
    let Ok(authority) = host.parse::<Authority>() else {
        return false;
    };
    if host.contains('@') || authority.port_u16().unwrap_or(80) != shared.port {
        return false;
    }
    if !authority.host().eq_ignore_ascii_case("localhost")
        && !authority
            .host()
            .parse()
            .is_ok_and(|ip| in_network(ip, shared.config.lan))
    {
        return false;
    }
    let origin = format!("http://{host}");
    if !headers
        .get_all(header::ORIGIN)
        .iter()
        .all(|h| h == origin.as_str())
    {
        return false;
    }
    if req.uri().path().starts_with("/api/") || req.uri().path() == "/mcp" {
        return headers
            .get("sec-fetch-site")
            .is_none_or(|v| v == "same-origin" || v == "none");
    }
    true
}

async fn guard_origin(
    State(shared): State<Arc<Shared>>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    req: Request,
    next: Next,
) -> Response {
    if !check_origin(&shared, peer, &req) {
        return FORBIDDEN.into_response();
    }
    let mut response = next.run(req).await;
    let headers = response.headers_mut();
    headers.insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("private, no-store"),
    );
    headers.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    headers.insert(header::X_FRAME_OPTIONS, HeaderValue::from_static("DENY"));
    headers.insert(
        header::REFERRER_POLICY,
        HeaderValue::from_static("no-referrer"),
    );
    headers.insert(
        "cross-origin-resource-policy",
        HeaderValue::from_static("same-origin"),
    );
    headers.entry(header::CONTENT_SECURITY_POLICY).or_insert(HeaderValue::from_static(
        "default-src 'self'; style-src 'self' 'unsafe-inline'; img-src 'self' data: blob:; object-src 'none'; base-uri 'none'; frame-ancestors 'none'; form-action 'self'",
    ));
    response
}

async fn authenticate(
    State(shared): State<Arc<Shared>>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    mut req: Request,
    next: Next,
) -> ApiResult<Response> {
    let mcp = req.uri().path() == "/mcp";
    let index = if let Some(value) = req.headers().get(header::AUTHORIZATION) {
        let token = value
            .to_str()
            .ok()
            .and_then(|s| s.strip_prefix("Bearer "))
            .ok_or(UNAUTHORIZED)?;
        shared.token_index(token).ok_or(UNAUTHORIZED)?
    } else if !mcp {
        let id = cookie(req.headers(), shared.port).ok_or(UNAUTHORIZED)?;
        let sessions = shared.sessions.lock().map_err(|_| INTERNAL)?;
        sessions
            .get(id)
            .filter(|session| session.expires > Instant::now())
            .ok_or(UNAUTHORIZED)?
            .grant
    } else {
        return Err(UNAUTHORIZED);
    };
    let client = Client {
        shared,
        index,
        peer,
    };
    if mcp && !matches!(client.grant().role.as_str(), "agent" | "viewer") {
        return Err(FORBIDDEN);
    }
    req.extensions_mut().insert(client);
    Ok(next.run(req).await)
}

#[derive(Deserialize)]
struct Login {
    token: String,
}

async fn login(
    State(shared): State<Arc<Shared>>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Json(form): Json<Login>,
) -> ApiResult<Response> {
    let Some(index) = shared.token_index(form.token.trim()) else {
        shared.record(None, peer, "login_denied", &[]);
        return Err(UNAUTHORIZED);
    };
    let client = Client {
        shared: shared.clone(),
        index,
        peer,
    };
    client.record("login", &[]);
    let result = api::session(Extension(client)).await?;
    let id = secret();
    let now = Instant::now();
    let mut sessions = shared.sessions.lock().map_err(|_| INTERNAL)?;
    sessions.retain(|_, session| session.expires > now);
    if let Some(previous) = cookie(&headers, shared.port) {
        sessions.remove(previous);
    }
    if sessions.len() >= 256 {
        return Err(ApiError(
            StatusCode::TOO_MANY_REQUESTS,
            "Too many active sessions",
        ));
    }
    sessions.insert(
        id.clone(),
        Session {
            grant: index,
            expires: now + Duration::from_secs(28800),
        },
    );
    let value = format!(
        "re_session_{}={id}; HttpOnly; SameSite=Strict; Path=/api; Max-Age=28800",
        shared.port
    );
    Ok(([(header::SET_COOKIE, value)], result).into_response())
}

async fn logout(State(shared): State<Arc<Shared>>, headers: HeaderMap) -> ApiResult<Response> {
    if let Some(id) = cookie(&headers, shared.port) {
        shared.sessions.lock().map_err(|_| INTERNAL)?.remove(id);
    }
    let value = format!(
        "re_session_{}=; HttpOnly; SameSite=Strict; Path=/api; Max-Age=0",
        shared.port
    );
    Ok(([(header::SET_COOKIE, value)], Json(json!({"ok":true}))).into_response())
}

fn router(shared: Arc<Shared>) -> Router {
    let protected = Router::new()
        .route("/api/session", get(api::session))
        .route("/api/revision", get(api::revision))
        .route("/api/search", post(api::search))
        .route("/api/facets", post(api::facets))
        .route("/api/assets", patch(api::edit))
        .route("/api/assets/{id}", get(api::detail))
        .route("/api/assets/{id}/{mode}", get(api::media))
        .route("/api/upload", post(upload::receive))
        .route("/mcp", post(mcp::handle))
        .route_layer(middleware::from_fn_with_state(shared.clone(), authenticate));
    protected
        .route("/api/login", post(login))
        .route("/api/logout", post(logout))
        .with_state(shared.clone())
        .merge(web::router())
        .layer(DefaultBodyLimit::max(128 * 1024))
        .layer(RequestBodyTimeoutLayer::new(Duration::from_secs(45)))
        .layer(middleware::from_fn_with_state(shared, guard_origin))
}

/// Starts a listener owned by the desktop app. Recreate it after grant changes.
pub fn start(catalog: Catalog, config: Config, dir: &Path) -> anyhow::Result<Server> {
    let host = if config.lan {
        Ipv4Addr::UNSPECIFIED
    } else {
        Ipv4Addr::LOCALHOST
    };
    let listener = TcpListener::bind((host, config.port))?;
    listener.set_nonblocking(true)?;
    let port = listener.local_addr()?.port();
    fs::create_dir_all(dir)?;
    let audit = Audit {
        file: Some(Audit::open(dir)?),
        dir: dir.into(),
    };
    let shared = Arc::new(Shared {
        catalog,
        config,
        port,
        audit: Mutex::new(audit),
        sessions: Mutex::default(),
        uploads: Arc::new(Semaphore::new(2)),
        thumbnails: Arc::new(Semaphore::new(3)),
        workers: Arc::new(Semaphore::new(12)),
    });
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    let listener = {
        let _entered = rt.enter();
        tokio::net::TcpListener::from_std(listener)?
    };
    let app = router(shared);
    let (stop, stopped) = oneshot::channel();
    let worker = std::thread::Builder::new().name("xg-asset-manager-server".into()).spawn(move || {
        rt.block_on(async {
            tokio::select! {
                result = axum::serve(listener, app.into_make_service_with_connect_info::<SocketAddr>()) => {
                    if let Err(err) = result {
                        eprintln!("HTTP service stopped: {err}");
                    }
                },
                _ = stopped => {}
            }
        });
        rt.shutdown_timeout(Duration::from_millis(300));
    })?;
    Ok(Server {
        port,
        stop: Some(stop),
        worker: Some(worker),
    })
}
