use crate::auth::{cookie_value, Sessions};
use crate::config::Config;
use crate::fs_utils;
use crate::logger;
use crate::thumbs;

use axum::body::Body;
use axum::extract::{ConnectInfo, Multipart, Query, State};
use axum::http::{header, HeaderMap, StatusCode};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::json;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;
use tokio::io::{AsyncReadExt, AsyncSeekExt};
use tokio_util::io::ReaderStream;

/// Shared application state passed to every handler.
#[derive(Clone)]
pub struct AppState {
    pub config: Arc<Config>,
    pub sessions: Arc<Sessions>,
    pub cache_dir: PathBuf,
}

/// Common query string carrying a path relative to the served root.
#[derive(Debug, Deserialize)]
struct PathQuery {
    #[serde(default)]
    path: String,
}

/// Query string for the search endpoint.
#[derive(Debug, Deserialize)]
struct SearchQuery {
    #[serde(default)]
    path: String,
    #[serde(default)]
    q: String,
}

/// Body for the login endpoint.
#[derive(Debug, Deserialize)]
struct LoginBody {
    password: String,
}

#[derive(Debug, Deserialize)]
struct RenameBody {
    path: String,
    name: String,
}

#[derive(Debug, Deserialize)]
struct SinglePathBody {
    path: String,
}

#[derive(Debug, Deserialize)]
struct CreateBody {
    path: String,
    name: String,
}

#[derive(Debug, Deserialize)]
struct TwoPathBody {
    src: String,
    dst: String,
}

/// The bundled web assets are compiled into the binary so the program has
/// no runtime dependency on any external file.
const INDEX_HTML: &str = include_str!("../web/index.html");
const APP_JS: &str = include_str!("../web/app.js");
const STYLE_CSS: &str = include_str!("../web/style.css");

/// Build the full router from the shared state.
pub fn build_router(state: AppState) -> Router {
    // Routes that must work before the user has authenticated.
    let public = Router::new()
        .route("/", get(index_html))
        .route("/static/app.js", get(app_js))
        .route("/static/style.css", get(style_css))
        .route("/api/meta", get(api_meta))
        .route("/api/login", post(api_login));

    // Routes that require a valid session when a password is configured.
    let protected = Router::new()
        .route("/api/list", get(api_list))
        .route("/api/search", get(api_search))
        .route("/api/file", get(api_file))
        .route("/api/thumb", get(api_thumb))
        .route("/api/upload", post(api_upload))
        .route("/api/rename", post(api_rename))
        .route("/api/delete", post(api_delete))
        .route("/api/mkdir", post(api_mkdir))
        .route("/api/touch", post(api_touch))
        .route("/api/move", post(api_move))
        .route("/api/copy", post(api_copy))
        .layer(middleware::from_fn_with_state(state.clone(), auth_guard));

    public
        .merge(protected)
        .layer(middleware::from_fn_with_state(
            state.clone(),
            logging_middleware,
        ))
        .with_state(state)
}

/// Return whether the request carries a valid session token.
fn request_is_authed(state: &AppState, headers: &HeaderMap) -> bool {
    if state.config.password.is_none() {
        return true;
    }
    headers
        .get(header::COOKIE)
        .and_then(|v| v.to_str().ok())
        .and_then(|c| cookie_value(c, "servethis_token").map(|t| t.to_string()))
        .map(|token| state.sessions.is_valid(&token))
        .unwrap_or(false)
}

/// Middleware that blocks protected routes until a session exists.
async fn auth_guard(
    State(state): State<AppState>,
    request: axum::extract::Request,
    next: Next,
) -> Response {
    if request_is_authed(&state, request.headers()) {
        next.run(request).await
    } else {
        (
            StatusCode::UNAUTHORIZED,
            Json(json!({ "error": "authentication required" })),
        )
            .into_response()
    }
}

/// Middleware that logs every request except /api/login (handled by the handler).
async fn logging_middleware(
    State(state): State<AppState>,
    request: axum::extract::Request,
    next: Next,
) -> Response {
    use crate::cli::LoggingMode;

    let mode = state.config.logging;

    if mode == LoggingMode::None {
        return next.run(request).await;
    }

    // /api/login auth events are logged by the handler so it can include the
    // attempted password; skip it here to avoid a redundant request line.
    let http_path = request.uri().path().to_string();
    if http_path == "/api/login" {
        return next.run(request).await;
    }

    let ip = request
        .extensions()
        .get::<ConnectInfo<SocketAddr>>()
        .map(|ci| ci.0.ip().to_string())
        .unwrap_or_else(|| "unknown".to_string());

    let ua = request
        .headers()
        .get(header::USER_AGENT)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("-")
        .to_string();

    // Decode the ?path= query param used by smart-mode display.
    let query_path = request
        .uri()
        .query()
        .and_then(|q| {
            q.split('&')
                .find(|s| s.starts_with("path="))
                .and_then(|s| urlencoding::decode(&s[5..]).ok())
                .map(|s| s.into_owned())
        })
        .unwrap_or_default();

    let response = next.run(request).await;
    let status = response.status().as_u16();

    logger::log_request(mode, status, &http_path, &query_path, &ip, &ua);

    response
}

/// Serve the single page application shell.
async fn index_html() -> Response {
    (
        [(header::CONTENT_TYPE, "text/html; charset=utf-8")],
        INDEX_HTML,
    )
        .into_response()
}

/// Serve the application JavaScript.
async fn app_js() -> Response {
    (
        [(header::CONTENT_TYPE, "application/javascript; charset=utf-8")],
        APP_JS,
    )
        .into_response()
}

/// Serve the application stylesheet.
async fn style_css() -> Response {
    (
        [(header::CONTENT_TYPE, "text/css; charset=utf-8")],
        STYLE_CSS,
    )
        .into_response()
}

/// Report server capabilities and the current authentication status.
async fn api_meta(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let root_name = state
        .config
        .root
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| "root".to_string());

    Json(json!({
        "auth_required": state.config.password.is_some(),
        "authed": request_is_authed(&state, &headers),
        "allow_upload": state.config.allow_upload,
        "allow_index": state.config.allow_index,
        "root_name": root_name,
    }))
    .into_response()
}

/// Validate a password and start a session by setting a cookie.
async fn api_login(
    State(state): State<AppState>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Json(body): Json<LoginBody>,
) -> Response {
    let ip = peer.ip().to_string();
    let ua = headers
        .get(header::USER_AGENT)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("-")
        .to_string();

    let Some(expected) = state.config.password.as_ref() else {
        // No password configured means there is nothing to log in to.
        return Json(json!({ "ok": true })).into_response();
    };

    if &body.password != expected {
        logger::log_auth_fail(
            state.config.logging,
            state.config.log_wrong_password,
            &body.password,
            &ip,
            &ua,
        );
        return (
            StatusCode::UNAUTHORIZED,
            Json(json!({ "error": "invalid password" })),
        )
            .into_response();
    }

    let token = state.sessions.issue();
    let cookie = format!("servethis_token={token}; Path=/; HttpOnly; SameSite=Strict");

    (
        StatusCode::OK,
        [(header::SET_COOKIE, cookie)],
        Json(json!({ "ok": true })),
    )
        .into_response()
}

/// List the contents of a directory relative to the served root.
async fn api_list(State(state): State<AppState>, Query(q): Query<PathQuery>) -> Response {
    if !state.config.allow_index {
        return (
            StatusCode::FORBIDDEN,
            Json(json!({ "error": "directory listing is disabled" })),
        )
            .into_response();
    }

    let Some(dir) = fs_utils::safe_join(&state.config.root, &q.path) else {
        return (StatusCode::BAD_REQUEST, Json(json!({ "error": "invalid path" }))).into_response();
    };

    if !dir.is_dir() {
        return (StatusCode::NOT_FOUND, Json(json!({ "error": "not a directory" }))).into_response();
    }

    match fs_utils::list_dir(&state.config.root, &dir) {
        Ok(entries) => Json(json!({ "path": q.path, "entries": entries })).into_response(),
        Err(_) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": "could not read directory" })),
        )
            .into_response(),
    }
}

/// Search the served tree for entries whose name matches a query.
async fn api_search(State(state): State<AppState>, Query(q): Query<SearchQuery>) -> Response {
    if !state.config.allow_index {
        return (
            StatusCode::FORBIDDEN,
            Json(json!({ "error": "search is disabled" })),
        )
            .into_response();
    }

    if q.q.trim().is_empty() {
        return Json(json!({ "entries": [] })).into_response();
    }

    let Some(start) = fs_utils::safe_join(&state.config.root, &q.path) else {
        return (StatusCode::BAD_REQUEST, Json(json!({ "error": "invalid path" }))).into_response();
    };

    let results = fs_utils::search(&state.config.root, &start, q.q.trim());
    Json(json!({ "entries": results })).into_response()
}

/// Stream a file to the client with support for HTTP range requests so that
/// audio and video can be sought in the browser.
async fn api_file(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(q): Query<PathQuery>,
) -> Response {
    let Some(full) = fs_utils::safe_join(&state.config.root, &q.path) else {
        return (StatusCode::BAD_REQUEST, "invalid path").into_response();
    };

    if !full.is_file() {
        return (StatusCode::NOT_FOUND, "not found").into_response();
    }

    let Ok(meta) = tokio::fs::metadata(&full).await else {
        return (StatusCode::NOT_FOUND, "not found").into_response();
    };
    let total = meta.len();

    let content_type = mime_guess::from_path(&full)
        .first_or_octet_stream()
        .to_string();

    let Ok(mut file) = tokio::fs::File::open(&full).await else {
        return (StatusCode::INTERNAL_SERVER_ERROR, "open failed").into_response();
    };

    // Parse a single byte range of the form "bytes=start-end" when present.
    let range = headers
        .get(header::RANGE)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| parse_range(v, total));

    if let Some((start, end)) = range {
        let length = end - start + 1;
        if file.seek(std::io::SeekFrom::Start(start)).await.is_err() {
            return (StatusCode::INTERNAL_SERVER_ERROR, "seek failed").into_response();
        }
        let limited = file.take(length);
        let stream = ReaderStream::new(limited);
        let body = Body::from_stream(stream);

        return Response::builder()
            .status(StatusCode::PARTIAL_CONTENT)
            .header(header::CONTENT_TYPE, content_type)
            .header(header::ACCEPT_RANGES, "bytes")
            .header(header::CONTENT_LENGTH, length)
            .header(
                header::CONTENT_RANGE,
                format!("bytes {start}-{end}/{total}"),
            )
            .body(body)
            .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response());
    }

    // No range requested: stream the whole file.
    let stream = ReaderStream::new(file);
    let body = Body::from_stream(stream);

    Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, content_type)
        .header(header::ACCEPT_RANGES, "bytes")
        .header(header::CONTENT_LENGTH, total)
        .body(body)
        .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response())
}

/// Parse a Range header value, returning an inclusive (start, end) pair.
/// Only the first range in the header is honoured.
fn parse_range(value: &str, total: u64) -> Option<(u64, u64)> {
    let value = value.strip_prefix("bytes=")?;
    let first = value.split(',').next()?.trim();
    let (start_str, end_str) = first.split_once('-')?;

    if total == 0 {
        return None;
    }
    let last = total - 1;

    if start_str.is_empty() {
        // A suffix range such as "-500" means the final N bytes.
        let n: u64 = end_str.parse().ok()?;
        if n == 0 {
            return None;
        }
        let start = total.saturating_sub(n);
        return Some((start, last));
    }

    let start: u64 = start_str.parse().ok()?;
    let end: u64 = if end_str.is_empty() {
        last
    } else {
        end_str.parse().ok()?
    };

    if start > end || start > last {
        return None;
    }
    Some((start, end.min(last)))
}

/// Return a generated thumbnail for an image file as JPEG bytes.
async fn api_thumb(State(state): State<AppState>, Query(q): Query<PathQuery>) -> Response {
    let Some(full) = fs_utils::safe_join(&state.config.root, &q.path) else {
        return (StatusCode::BAD_REQUEST, "invalid path").into_response();
    };

    let kind = fs_utils::classify(&full, full.is_dir());
    if !fs_utils::supports_thumb(&kind, &full) {
        return (StatusCode::NOT_FOUND, "no thumbnail").into_response();
    }

    let cache_dir = state.cache_dir.clone();
    // Thumbnail work is blocking, so run it off the async runtime threads.
    let result = tokio::task::spawn_blocking(move || thumbs::get_or_create(&cache_dir, &full)).await;

    match result {
        Ok(Some(bytes)) => Response::builder()
            .status(StatusCode::OK)
            .header(header::CONTENT_TYPE, "image/jpeg")
            .header(header::CACHE_CONTROL, "public, max-age=86400")
            .body(Body::from(bytes))
            .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response()),
        _ => (StatusCode::NOT_FOUND, "no thumbnail").into_response(),
    }
}

/// Accept one or more uploaded files into a directory under the served root.
async fn api_upload(
    State(state): State<AppState>,
    Query(q): Query<PathQuery>,
    mut multipart: Multipart,
) -> Response {
    if !state.config.allow_upload {
        return (
            StatusCode::FORBIDDEN,
            Json(json!({ "error": "uploads are disabled" })),
        )
            .into_response();
    }

    let Some(dir) = fs_utils::safe_join(&state.config.root, &q.path) else {
        return (StatusCode::BAD_REQUEST, Json(json!({ "error": "invalid path" }))).into_response();
    };
    if !dir.is_dir() {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "destination is not a directory" })),
        )
            .into_response();
    }

    let mut saved = Vec::new();

    while let Ok(Some(field)) = multipart.next_field().await {
        let Some(raw_name) = field.file_name().map(|s| s.to_string()) else {
            continue;
        };

        // Keep only the final path component to neutralise directory traversal.
        let clean = raw_name
            .rsplit(['/', '\\'])
            .next()
            .unwrap_or("upload")
            .to_string();
        if clean.is_empty() || clean == "." || clean == ".." {
            continue;
        }

        let Ok(bytes) = field.bytes().await else {
            continue;
        };

        let target = dir.join(&clean);
        if tokio::fs::write(&target, &bytes).await.is_ok() {
            saved.push(clean);
        }
    }

    Json(json!({ "ok": true, "saved": saved })).into_response()
}

fn upload_guard(allow_upload: bool) -> Option<Response> {
    if !allow_upload {
        Some(
            (
                StatusCode::FORBIDDEN,
                Json(json!({ "error": "uploads are disabled" })),
            )
                .into_response(),
        )
    } else {
        None
    }
}

fn validate_name(name: &str) -> bool {
    !name.is_empty() && name != "." && name != ".." && !name.contains(['/', '\\'])
}

async fn api_rename(State(state): State<AppState>, Json(body): Json<RenameBody>) -> Response {
    if let Some(r) = upload_guard(state.config.allow_upload) {
        return r;
    }
    let Some(src) = fs_utils::safe_join(&state.config.root, &body.path) else {
        return (StatusCode::BAD_REQUEST, Json(json!({ "error": "invalid path" }))).into_response();
    };
    let name = body.name.trim();
    if !validate_name(name) {
        return (StatusCode::BAD_REQUEST, Json(json!({ "error": "invalid name" }))).into_response();
    }
    let Some(parent) = src.parent() else {
        return (StatusCode::BAD_REQUEST, Json(json!({ "error": "cannot rename root" }))).into_response();
    };
    let dst = parent.join(name);
    if !dst.starts_with(&state.config.root) {
        return (StatusCode::FORBIDDEN, Json(json!({ "error": "path escape" }))).into_response();
    }
    match std::fs::rename(&src, &dst) {
        Ok(_) => Json(json!({ "ok": true })).into_response(),
        Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({ "error": e.to_string() }))).into_response(),
    }
}

async fn api_delete(State(state): State<AppState>, Json(body): Json<SinglePathBody>) -> Response {
    if let Some(r) = upload_guard(state.config.allow_upload) {
        return r;
    }
    let Some(path) = fs_utils::safe_join(&state.config.root, &body.path) else {
        return (StatusCode::BAD_REQUEST, Json(json!({ "error": "invalid path" }))).into_response();
    };
    if path == state.config.root {
        return (StatusCode::FORBIDDEN, Json(json!({ "error": "cannot delete root" }))).into_response();
    }
    let result = if path.is_dir() {
        std::fs::remove_dir_all(&path)
    } else {
        std::fs::remove_file(&path)
    };
    match result {
        Ok(_) => Json(json!({ "ok": true })).into_response(),
        Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({ "error": e.to_string() }))).into_response(),
    }
}

async fn api_mkdir(State(state): State<AppState>, Json(body): Json<CreateBody>) -> Response {
    if let Some(r) = upload_guard(state.config.allow_upload) {
        return r;
    }
    let name = body.name.trim();
    if !validate_name(name) {
        return (StatusCode::BAD_REQUEST, Json(json!({ "error": "invalid name" }))).into_response();
    }
    let Some(parent) = fs_utils::safe_join(&state.config.root, &body.path) else {
        return (StatusCode::BAD_REQUEST, Json(json!({ "error": "invalid path" }))).into_response();
    };
    let new_dir = parent.join(name);
    if !new_dir.starts_with(&state.config.root) {
        return (StatusCode::FORBIDDEN, Json(json!({ "error": "path escape" }))).into_response();
    }
    match std::fs::create_dir(&new_dir) {
        Ok(_) => Json(json!({ "ok": true })).into_response(),
        Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({ "error": e.to_string() }))).into_response(),
    }
}

async fn api_touch(State(state): State<AppState>, Json(body): Json<CreateBody>) -> Response {
    if let Some(r) = upload_guard(state.config.allow_upload) {
        return r;
    }
    let name = body.name.trim();
    if !validate_name(name) {
        return (StatusCode::BAD_REQUEST, Json(json!({ "error": "invalid name" }))).into_response();
    }
    let Some(parent) = fs_utils::safe_join(&state.config.root, &body.path) else {
        return (StatusCode::BAD_REQUEST, Json(json!({ "error": "invalid path" }))).into_response();
    };
    let new_file = parent.join(name);
    if !new_file.starts_with(&state.config.root) {
        return (StatusCode::FORBIDDEN, Json(json!({ "error": "path escape" }))).into_response();
    }
    match std::fs::File::create(&new_file) {
        Ok(_) => Json(json!({ "ok": true })).into_response(),
        Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({ "error": e.to_string() }))).into_response(),
    }
}

async fn api_move(State(state): State<AppState>, Json(body): Json<TwoPathBody>) -> Response {
    if let Some(r) = upload_guard(state.config.allow_upload) {
        return r;
    }
    let Some(src) = fs_utils::safe_join(&state.config.root, &body.src) else {
        return (StatusCode::BAD_REQUEST, Json(json!({ "error": "invalid source" }))).into_response();
    };
    let Some(dst_dir) = fs_utils::safe_join(&state.config.root, &body.dst) else {
        return (StatusCode::BAD_REQUEST, Json(json!({ "error": "invalid destination" }))).into_response();
    };
    if !dst_dir.is_dir() {
        return (StatusCode::BAD_REQUEST, Json(json!({ "error": "destination is not a directory" }))).into_response();
    }
    let Some(name) = src.file_name() else {
        return (StatusCode::BAD_REQUEST, Json(json!({ "error": "source has no name" }))).into_response();
    };
    let dst = dst_dir.join(name);
    if !dst.starts_with(&state.config.root) {
        return (StatusCode::FORBIDDEN, Json(json!({ "error": "path escape" }))).into_response();
    }
    match std::fs::rename(&src, &dst) {
        Ok(_) => Json(json!({ "ok": true })).into_response(),
        Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({ "error": e.to_string() }))).into_response(),
    }
}

async fn api_copy(State(state): State<AppState>, Json(body): Json<TwoPathBody>) -> Response {
    if let Some(r) = upload_guard(state.config.allow_upload) {
        return r;
    }
    let Some(src) = fs_utils::safe_join(&state.config.root, &body.src) else {
        return (StatusCode::BAD_REQUEST, Json(json!({ "error": "invalid source" }))).into_response();
    };
    let Some(dst_dir) = fs_utils::safe_join(&state.config.root, &body.dst) else {
        return (StatusCode::BAD_REQUEST, Json(json!({ "error": "invalid destination" }))).into_response();
    };
    if !dst_dir.is_dir() {
        return (StatusCode::BAD_REQUEST, Json(json!({ "error": "destination is not a directory" }))).into_response();
    }
    let Some(name) = src.file_name() else {
        return (StatusCode::BAD_REQUEST, Json(json!({ "error": "source has no name" }))).into_response();
    };
    let dst = dst_dir.join(name);
    if !dst.starts_with(&state.config.root) {
        return (StatusCode::FORBIDDEN, Json(json!({ "error": "path escape" }))).into_response();
    }
    let result = tokio::task::spawn_blocking(move || fs_utils::copy_entry(&src, &dst)).await;
    match result {
        Ok(Ok(_)) => Json(json!({ "ok": true })).into_response(),
        Ok(Err(e)) => (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({ "error": e.to_string() }))).into_response(),
        Err(_) => (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({ "error": "copy task failed" }))).into_response(),
    }
}
