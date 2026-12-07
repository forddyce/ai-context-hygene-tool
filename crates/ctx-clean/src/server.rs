//! Local web UI server: binds to 127.0.0.1 only and serves the embedded Svelte app plus a
//! small JSON API.
//!
//! Security model (the UI will later be able to move files, so this is set up from day one):
//! - Listens on the loopback interface only.
//! - A random per-session token in the printed URL is exchanged for an `HttpOnly`,
//!   `SameSite=Strict` cookie; every `/api` call requires it.
//! - The `Host` header must be `127.0.0.1:PORT` or `localhost:PORT` (DNS-rebinding defense).
//! - State-changing requests must be `POST` with a matching `Origin`.
//! - File previews are limited to paths that appear in the current report.

use std::path::PathBuf;
use std::sync::{Arc, RwLock};

use anyhow::Context;
use axum::extract::{Query, Request, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, Uri, header};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use ctx_clean_core::{
    ActionKind, ActionRequest, AgentKind, ClaudeTarget, Report, ScanOptions, actions, scan,
};
use rust_embed::Embed;
use serde::{Deserialize, Serialize};

/// Cookie names are suffixed with the port: browsers share cookies across ports on the
/// same host, so two `ctx-clean ui` sessions would otherwise overwrite each other.
const COOKIE_PREFIX: &str = "ctx_clean_session_";
/// File previews larger than this are truncated.
const MAX_PREVIEW_BYTES: usize = 512 * 1024;
const CSP: &str = "default-src 'self'; script-src 'self'; style-src 'self' 'unsafe-inline'; \
img-src 'self' data:; connect-src 'self'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'";

#[derive(Embed)]
#[folder = "$CARGO_MANIFEST_DIR/web-dist"]
#[allow_missing = true]
struct Assets;

const MISSING_UI: &str = r#"<!doctype html>
<html lang="en"><head><meta charset="utf-8"><meta name="color-scheme" content="dark">
<title>ctx-clean</title></head>
<body style="font-family: system-ui, sans-serif; max-width: 40rem; margin: 4rem auto; padding: 0 1rem">
<h1>ctx-clean</h1>
<p>The web UI was not built into this binary.</p>
<p>Build it, then rebuild the CLI:</p>
<pre>cd web
npm ci
npm run build
cd ..
cargo build --release</pre>
<p>The JSON API is still available at <code>/api/report</code>.</p>
</body></html>"#;

pub struct AppState {
    root: PathBuf,
    opts: ScanOptions,
    token: String,
    port: u16,
    report: RwLock<Arc<Report>>,
}

impl AppState {
    pub fn new(root: PathBuf, opts: ScanOptions, token: String, port: u16, report: Report) -> Self {
        AppState {
            root,
            opts,
            token,
            port,
            report: RwLock::new(Arc::new(report)),
        }
    }

    fn report(&self) -> Arc<Report> {
        self.report.read().expect("report lock poisoned").clone()
    }

    fn cookie_name(&self) -> String {
        format!("{COOKIE_PREFIX}{}", self.port)
    }

    fn allowed_hosts(&self) -> [String; 2] {
        [
            format!("127.0.0.1:{}", self.port),
            format!("localhost:{}", self.port),
        ]
    }
}

type Shared = Arc<AppState>;

/// Constant-time string comparison for the session token.
fn ct_eq(a: &str, b: &str) -> bool {
    a.len() == b.len()
        && a.bytes()
            .zip(b.bytes())
            .fold(0u8, |acc, (x, y)| acc | (x ^ y))
            == 0
}

pub fn new_token() -> anyhow::Result<String> {
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes).map_err(|e| anyhow::anyhow!("no secure randomness: {e}"))?;
    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}

fn forbidden(msg: &'static str) -> Response {
    (StatusCode::FORBIDDEN, msg).into_response()
}

fn has_session(state: &AppState, headers: &HeaderMap) -> bool {
    let name = state.cookie_name();
    headers
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(';'))
        .filter_map(|kv| kv.trim().split_once('='))
        .any(|(k, v)| k == name && ct_eq(v, &state.token))
}

/// Runs on every request: Host check, then security headers on the response.
async fn guard(State(state): State<Shared>, req: Request, next: Next) -> Response {
    let host_ok = req
        .headers()
        .get(header::HOST)
        .and_then(|h| h.to_str().ok())
        .is_some_and(|h| state.allowed_hosts().iter().any(|a| a == h));
    if !host_ok {
        return forbidden("Forbidden: unexpected Host header");
    }

    let is_api = req.uri().path().starts_with("/api/");
    if is_api && req.uri().path() != "/api/session" && !has_session(&state, req.headers()) {
        return (
            StatusCode::UNAUTHORIZED,
            "Unauthorized: open the link printed in the terminal",
        )
            .into_response();
    }
    if req.method() == axum::http::Method::POST {
        let origin_ok = req
            .headers()
            .get(header::ORIGIN)
            .and_then(|o| o.to_str().ok())
            .is_some_and(|o| {
                state
                    .allowed_hosts()
                    .iter()
                    .any(|h| o == format!("http://{h}"))
            });
        if !origin_ok {
            return forbidden("Forbidden: cross-origin request");
        }
    }

    let mut res = next.run(req).await;
    let h = res.headers_mut();
    h.insert(
        header::CONTENT_SECURITY_POLICY,
        HeaderValue::from_static(CSP),
    );
    h.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    h.insert(
        header::REFERRER_POLICY,
        HeaderValue::from_static("no-referrer"),
    );
    if is_api {
        h.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    }
    res
}

#[derive(Deserialize)]
struct SessionQuery {
    t: Option<String>,
    /// In-app page to land on, e.g. `/#/treemap`. Anything else falls back to `/`.
    next: Option<String>,
}

/// Exchange the URL token for a session cookie, then redirect to the app (dropping the
/// token from the address bar).
async fn session(State(state): State<Shared>, Query(q): Query<SessionQuery>) -> Response {
    if !q.t.is_some_and(|t| ct_eq(&t, &state.token)) {
        return forbidden("Forbidden: invalid or missing session token");
    }
    let cookie = format!(
        "{}={}; HttpOnly; SameSite=Strict; Path=/",
        state.cookie_name(),
        state.token
    );
    // Only hash routes of this app: no open redirect to other origins or paths.
    let target = q
        .next
        .filter(|n| n.starts_with("/#/") && !n.contains(['\r', '\n']))
        .unwrap_or_else(|| "/".to_string());
    let mut res = Redirect::to(&target).into_response();
    res.headers_mut().insert(
        header::SET_COOKIE,
        HeaderValue::from_str(&cookie).expect("hex token is a valid header"),
    );
    res
}

fn json_response(report: &Report) -> Response {
    match serde_json::to_vec(report) {
        Ok(body) => ([(header::CONTENT_TYPE, "application/json")], body).into_response(),
        Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response(),
    }
}

async fn get_report(State(state): State<Shared>) -> Response {
    json_response(&state.report())
}

async fn rescan(State(state): State<Shared>) -> Response {
    let (root, opts) = (state.root.clone(), state.opts.clone());
    match tokio::task::spawn_blocking(move || scan(&root, &opts)).await {
        Ok(Ok(report)) => {
            let report = Arc::new(report);
            *state.report.write().expect("report lock poisoned") = report.clone();
            json_response(&report)
        }
        Ok(Err(e)) => (StatusCode::INTERNAL_SERVER_ERROR, format!("{e:#}")).into_response(),
        Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response(),
    }
}

#[derive(Deserialize)]
struct FileQuery {
    path: String,
}

#[derive(Serialize)]
struct FilePreview {
    path: String,
    content: String,
    truncated: bool,
}

async fn get_file(State(state): State<Shared>, Query(q): Query<FileQuery>) -> Response {
    // Only files listed in the report can be read: no traversal, no ignored or binary files.
    if !state.report().files.iter().any(|f| f.path == q.path) {
        return (StatusCode::NOT_FOUND, "Not found").into_response();
    }
    let full = state.root.join(&q.path);
    match tokio::fs::read(&full).await {
        Ok(mut bytes) => {
            let truncated = bytes.len() > MAX_PREVIEW_BYTES;
            bytes.truncate(MAX_PREVIEW_BYTES);
            Json(FilePreview {
                path: q.path,
                content: String::from_utf8_lossy(&bytes).into_owned(),
                truncated,
            })
            .into_response()
        }
        Err(e) => (StatusCode::NOT_FOUND, e.to_string()).into_response(),
    }
}

#[derive(Deserialize)]
struct ActionBody {
    action: ActionKind,
    paths: Vec<String>,
    agents: Option<Vec<AgentKind>>,
    claude_target: Option<ClaudeTarget>,
}

impl ActionBody {
    fn request(self, dry_run: bool) -> ActionRequest {
        ActionRequest {
            action: self.action,
            paths: self.paths,
            agents: self.agents,
            claude_target: self.claude_target.unwrap_or_default(),
            dry_run,
        }
    }
}

fn action_error(e: anyhow::Error) -> Response {
    (StatusCode::BAD_REQUEST, format!("{e:#}")).into_response()
}

/// Dry-run an action: returns the exact change list, touches nothing.
async fn action_preview(State(state): State<Shared>, Json(body): Json<ActionBody>) -> Response {
    match actions::run_action(&state.root, &body.request(true)) {
        Ok(outcome) => Json(outcome).into_response(),
        Err(e) => action_error(e),
    }
}

/// Apply an action, then rescan automatically. Returns the outcome plus the new report.
async fn action_apply(State(state): State<Shared>, Json(body): Json<ActionBody>) -> Response {
    let (root, opts) = (state.root.clone(), state.opts.clone());
    let result = tokio::task::spawn_blocking(move || {
        let outcome = actions::run_action(&root, &body.request(false))?;
        let report = scan(&root, &opts)?;
        Ok::<_, anyhow::Error>((outcome, report))
    })
    .await;
    match result {
        Ok(Ok((outcome, report))) => {
            let report = Arc::new(report);
            *state.report.write().expect("report lock poisoned") = report.clone();
            Json(serde_json::json!({ "outcome": outcome, "report": report.as_ref() }))
                .into_response()
        }
        Ok(Err(e)) => action_error(e),
        Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response(),
    }
}

async fn get_manifest(State(state): State<Shared>) -> Response {
    match actions::list_manifest(&state.root) {
        Ok(m) => Json(m).into_response(),
        Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, format!("{e:#}")).into_response(),
    }
}

#[derive(Deserialize)]
struct RestoreBody {
    id: Option<String>,
}

/// Undo a manifest entry (all remaining when `id` is null), then rescan.
async fn do_restore(State(state): State<Shared>, Json(body): Json<RestoreBody>) -> Response {
    let (root, opts) = (state.root.clone(), state.opts.clone());
    let result = tokio::task::spawn_blocking(move || {
        let outcome = actions::restore(&root, body.id.as_deref())?;
        let report = scan(&root, &opts)?;
        Ok::<_, anyhow::Error>((outcome, report))
    })
    .await;
    match result {
        Ok(Ok((outcome, report))) => {
            let report = Arc::new(report);
            *state.report.write().expect("report lock poisoned") = report.clone();
            Json(serde_json::json!({ "outcome": outcome, "report": report.as_ref() }))
                .into_response()
        }
        Ok(Err(e)) => action_error(e),
        Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response(),
    }
}

async fn assets(uri: Uri) -> Response {
    let path = uri.path().trim_start_matches('/');
    let path = if path.is_empty() { "index.html" } else { path };
    match Assets::get(path) {
        Some(file) => {
            // Vite fingerprints everything under assets/, so it can be cached forever.
            let cache = if path.starts_with("assets/") {
                "public, max-age=31536000, immutable"
            } else {
                "no-cache"
            };
            (
                [
                    (header::CONTENT_TYPE, file.metadata.mimetype().to_string()),
                    (header::CACHE_CONTROL, cache.to_string()),
                ],
                file.data,
            )
                .into_response()
        }
        None if path == "index.html" => (
            [(header::CONTENT_TYPE, "text/html; charset=utf-8")],
            MISSING_UI,
        )
            .into_response(),
        None => (StatusCode::NOT_FOUND, "Not found").into_response(),
    }
}

pub fn router(state: Shared) -> Router {
    Router::new()
        .route("/api/session", get(session))
        .route("/api/report", get(get_report))
        .route("/api/rescan", post(rescan))
        .route("/api/file", get(get_file))
        .route("/api/actions/preview", post(action_preview))
        .route("/api/actions/apply", post(action_apply))
        .route("/api/manifest", get(get_manifest))
        .route("/api/restore", post(do_restore))
        .fallback(assets)
        .layer(middleware::from_fn_with_state(state.clone(), guard))
        .with_state(state)
}

pub struct ServeOptions {
    pub root: PathBuf,
    pub scan: ScanOptions,
    pub port: u16,
    pub open: bool,
}

pub async fn serve(opts: ServeOptions) -> anyhow::Result<()> {
    let (root, scan_opts) = (opts.root.clone(), opts.scan.clone());
    let report = tokio::task::spawn_blocking(move || scan(&root, &scan_opts)).await??;
    let root = PathBuf::from(&report.root);

    let listener = tokio::net::TcpListener::bind(("127.0.0.1", opts.port))
        .await
        .with_context(|| format!("cannot listen on 127.0.0.1:{}", opts.port))?;
    let port = listener.local_addr()?.port();
    let token = new_token()?;
    let url = format!("http://127.0.0.1:{port}/api/session?t={token}");

    println!("ctx-clean UI for {}", report.root);
    println!();
    println!("  {url}");
    println!();
    println!("Keep this link private: it grants access to this session. Press Ctrl+C to stop.");
    if opts.open && webbrowser::open(&url).is_err() {
        println!("(Could not open a browser; open the link above manually.)");
    }

    let state = Arc::new(AppState::new(root, opts.scan, token, port, report));
    axum::serve(listener, router(state))
        .with_graceful_shutdown(async {
            let _ = tokio::signal::ctrl_c().await;
        })
        .await?;
    println!("Stopped.");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::{Body, to_bytes};
    use axum::http::Method;
    use tower::ServiceExt;

    const PORT: u16 = 4321;
    const TOKEN: &str = "abc123";
    const COOKIE: &str = "ctx_clean_session_4321";

    fn app() -> (tempfile::TempDir, Router) {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("notes.md"), "hello\n").unwrap();
        let report = scan(dir.path(), &ScanOptions::default()).unwrap();
        let root = PathBuf::from(&report.root);
        let state = AppState::new(root, ScanOptions::default(), TOKEN.into(), PORT, report);
        (dir, router(Arc::new(state)))
    }

    fn req(method: Method, uri: &str) -> axum::http::request::Builder {
        Request::builder()
            .method(method)
            .uri(uri)
            .header(header::HOST, format!("127.0.0.1:{PORT}"))
    }

    fn authed(method: Method, uri: &str) -> axum::http::request::Builder {
        req(method, uri).header(header::COOKIE, format!("other=1; {COOKIE}={TOKEN}"))
    }

    async fn send(
        app: &Router,
        r: axum::http::request::Builder,
    ) -> (StatusCode, HeaderMap, String) {
        let res = app
            .clone()
            .oneshot(r.body(Body::empty()).unwrap())
            .await
            .unwrap();
        let (status, headers) = (res.status(), res.headers().clone());
        let body = to_bytes(res.into_body(), usize::MAX).await.unwrap();
        (status, headers, String::from_utf8_lossy(&body).into_owned())
    }

    #[tokio::test]
    async fn rejects_foreign_host() {
        let (_d, app) = app();
        let r = Request::builder()
            .uri("/")
            .header(header::HOST, "evil.example:4321");
        assert_eq!(send(&app, r).await.0, StatusCode::FORBIDDEN);
        let r = Request::builder()
            .uri("/")
            .header(header::HOST, "127.0.0.1:9999");
        assert_eq!(send(&app, r).await.0, StatusCode::FORBIDDEN);
        let r = Request::builder()
            .uri("/")
            .header(header::HOST, format!("localhost:{PORT}"));
        assert_eq!(send(&app, r).await.0, StatusCode::OK);
    }

    #[tokio::test]
    async fn api_requires_session_cookie() {
        let (_d, app) = app();
        assert_eq!(
            send(&app, req(Method::GET, "/api/report")).await.0,
            StatusCode::UNAUTHORIZED
        );
        let wrong =
            req(Method::GET, "/api/report").header(header::COOKIE, format!("{COOKIE}=nope"));
        assert_eq!(send(&app, wrong).await.0, StatusCode::UNAUTHORIZED);
        let (status, headers, body) = send(&app, authed(Method::GET, "/api/report")).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(headers[header::CACHE_CONTROL], "no-store");
        assert!(headers.contains_key(header::CONTENT_SECURITY_POLICY));
        assert!(body.contains("\"notes.md\""));
    }

    #[tokio::test]
    async fn session_exchanges_token_for_cookie() {
        let (_d, app) = app();
        assert_eq!(
            send(&app, req(Method::GET, "/api/session?t=bad")).await.0,
            StatusCode::FORBIDDEN
        );
        assert_eq!(
            send(&app, req(Method::GET, "/api/session")).await.0,
            StatusCode::FORBIDDEN
        );
        let (status, headers, _) =
            send(&app, req(Method::GET, &format!("/api/session?t={TOKEN}"))).await;
        assert_eq!(status, StatusCode::SEE_OTHER);
        assert_eq!(headers[header::LOCATION], "/");
        let cookie = headers[header::SET_COOKIE].to_str().unwrap();
        for (next, expected) in [
            ("%2F%23%2Ftreemap%3Fdir%3Dsrc", "/#/treemap?dir=src"),
            ("https%3A%2F%2Fevil.example", "/"),
            ("%2F%2Fevil.example", "/"),
            ("%2Fapi%2Freport", "/"),
        ] {
            let uri = format!("/api/session?t={TOKEN}&next={next}");
            let (_, h, _) = send(&app, req(Method::GET, &uri)).await;
            assert_eq!(h[header::LOCATION], expected, "{next}");
        }
        // A session cookie for another port's server is not accepted here.
        let other = req(Method::GET, "/api/report")
            .header(header::COOKIE, format!("ctx_clean_session_9999={TOKEN}"));
        assert_eq!(send(&app, other).await.0, StatusCode::UNAUTHORIZED);
        assert!(cookie.starts_with(&format!("{COOKIE}={TOKEN}")));
        assert!(cookie.contains("HttpOnly") && cookie.contains("SameSite=Strict"));
    }

    #[tokio::test]
    async fn file_preview_only_serves_reported_files() {
        let (dir, app) = app();
        std::fs::write(dir.path().join("secret.txt"), "added after scan\n").unwrap();
        let (status, _, body) = send(&app, authed(Method::GET, "/api/file?path=notes.md")).await;
        assert_eq!(status, StatusCode::OK);
        assert!(body.contains("hello"));
        for path in [
            "secret.txt",
            "../etc/passwd",
            "/etc/passwd",
            "notes.md/../secret.txt",
        ] {
            let uri = format!("/api/file?path={}", path.replace('/', "%2F"));
            assert_eq!(
                send(&app, authed(Method::GET, &uri)).await.0,
                StatusCode::NOT_FOUND,
                "{path}"
            );
        }
    }

    #[tokio::test]
    async fn post_requires_same_origin() {
        let (_d, app) = app();
        assert_eq!(
            send(&app, authed(Method::POST, "/api/rescan")).await.0,
            StatusCode::FORBIDDEN
        );
        let evil =
            authed(Method::POST, "/api/rescan").header(header::ORIGIN, "http://evil.example");
        assert_eq!(send(&app, evil).await.0, StatusCode::FORBIDDEN);
        let ok = authed(Method::POST, "/api/rescan")
            .header(header::ORIGIN, format!("http://127.0.0.1:{PORT}"));
        let (status, _, body) = send(&app, ok).await;
        assert_eq!(status, StatusCode::OK);
        assert!(body.contains("\"schema_version\""));
    }

    async fn send_json(
        app: &Router,
        method: Method,
        uri: &str,
        body: &str,
    ) -> (StatusCode, HeaderMap, String) {
        let r = authed(method, uri)
            .header(header::ORIGIN, format!("http://127.0.0.1:{PORT}"))
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(body.to_string()))
            .unwrap();
        let res = app.clone().oneshot(r).await.unwrap();
        let (status, headers) = (res.status(), res.headers().clone());
        let bytes = to_bytes(res.into_body(), usize::MAX).await.unwrap();
        (
            status,
            headers,
            String::from_utf8_lossy(&bytes).into_owned(),
        )
    }

    #[tokio::test]
    async fn action_preview_and_apply() {
        let (dir, app) = app();
        std::fs::create_dir(dir.path().join(".cursor")).unwrap();
        let body = r#"{"action":"ignore","paths":["notes.md"],"agents":["cursor"]}"#;

        // Preview changes nothing.
        let (status, _, text) = send_json(&app, Method::POST, "/api/actions/preview", body).await;
        assert_eq!(status, StatusCode::OK);
        assert!(text.contains(".cursorignore"));
        assert!(!dir.path().join(".cursorignore").exists());

        // Apply writes the file and returns a fresh report.
        let (status, _, text) = send_json(&app, Method::POST, "/api/actions/apply", body).await;
        assert_eq!(status, StatusCode::OK, "{text}");
        assert!(text.contains("\"entry_id\":\"m"));
        assert!(text.contains("\"report\""));
        assert!(dir.path().join(".cursorignore").exists());

        // Traversal is rejected.
        let (status, _, _) = send_json(
            &app,
            Method::POST,
            "/api/actions/apply",
            r#"{"action":"archive","paths":["../x.md"]}"#,
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
    }

    #[tokio::test]
    async fn manifest_and_restore() {
        let (dir, app) = app();
        let body = r#"{"action":"archive","paths":["notes.md"]}"#;
        send_json(&app, Method::POST, "/api/actions/apply", body).await;
        assert!(!dir.path().join("notes.md").exists());

        let (status, _, text) = send(&app, authed(Method::GET, "/api/manifest")).await;
        assert_eq!(status, StatusCode::OK);
        assert!(text.contains("\"action\":\"archive\""));

        let (status, _, _) = send_json(&app, Method::POST, "/api/restore", "{}").await;
        assert_eq!(status, StatusCode::OK);
        assert!(dir.path().join("notes.md").exists());
    }

    #[test]
    fn tokens_are_random_hex() {
        let (a, b) = (new_token().unwrap(), new_token().unwrap());
        assert_eq!(a.len(), 64);
        assert!(a.bytes().all(|c| c.is_ascii_hexdigit()));
        assert_ne!(a, b);
        assert!(ct_eq(&a, &a) && !ct_eq(&a, &b) && !ct_eq("a", "ab"));
    }
}
