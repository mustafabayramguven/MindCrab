//! HTTP server for IntCrab: MCP over Streamable HTTP (`/mcp`) and AI memory/review/activity/search REST API.

use crate::app::{AResult, App, AppError};
use crate::mcp::{self, Session};
use crate::scope::{Profile, Scope};
use crate::store::StoreExt;
use axum::body::Bytes;
use axum::extract::{Path, Query, State};
use axum::http::{Extensions, HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use crab_http::{
    ApiResult, AppLinks, BaseState, HttpConfig, Limiter, bearer, client_key, eq, mount_api,
    too_many,
};
use serde::Deserialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

pub struct Config {
    pub mcp_token: String,
    pub mcp_read_only: bool,
    pub mcp_profile: Profile,
}

pub struct Shared {
    pub app: Arc<App>,
    pub cfg: Config,
    pub base: Arc<BaseState>,
    sessions: Mutex<HashMap<String, String>>,
    mcp_limit: Limiter,
}

type St = State<Arc<Shared>>;

pub fn shared(app: Arc<App>, cfg: Config, web_token: String, cookie_secure: bool) -> Arc<Shared> {
    let base = BaseState::new(
        app.core_arc(),
        HttpConfig {
            app_name: "intcrab",
            web_token,
            cookie_secure,
            links: AppLinks::from_env(),
        },
    );
    Arc::new(Shared {
        app,
        cfg,
        base,
        sessions: Mutex::new(HashMap::new()),
        mcp_limit: Limiter::new(),
    })
}

async fn run<T, F>(st: &Arc<Shared>, f: F) -> ApiResult<T>
where
    T: Send + 'static,
    F: FnOnce(&App) -> AResult<T> + Send + 'static,
{
    let app = st.app.clone();
    crab_http::error::run_blocking(move || f(&app)).await
}

pub fn router<A: rust_embed::RustEmbed + Send + Sync + 'static>(st: Arc<Shared>) -> Router {
    let protected = Router::new()
        .route("/mcp-info", get(mcp_info))
        .route("/ai-ignore", get(get_ai_ignore).put(put_ai_ignore))
        .route(
            "/connections",
            get(list_connections).post(create_connection),
        )
        .route(
            "/connections/{id}",
            axum::routing::put(update_connection).delete(delete_connection),
        )
        .route("/activity", get(activity))
        .route("/activity/{id}", get(activity_diff))
        .route("/activity/{id}/undo", post(activity_undo))
        .route("/pending", get(pending))
        .route("/pending/{id}/approve", post(pending_approve))
        .route("/pending/{id}/reject", post(pending_reject))
        .route("/memory-review", get(memory_review))
        .route("/remove-line", post(remove_line))
        .route("/memory/{id}/archive", post(memory_archive))
        .route("/memory/{id}/confirm", post(memory_confirm))
        .route("/embed-status", get(embed_status))
        .route("/related", get(related))
        .route("/search", get(search))
        .with_state(st.clone());

    let api = mount_api(st.base.clone(), protected, &[]);
    let mcp = mcp_routes(st);

    crab_http::finish_router(
        Router::new()
            .nest("/api", api)
            .merge(mcp)
            .merge(crab_http::assets::routes::<A>()),
        crab_core::vault::MAX_FILE_BYTES + 1024 * 1024,
    )
}

/// MCP over Streamable HTTP: `/mcp`, `/mcp/` and the token-in-path variants.
pub fn mcp_routes(st: Arc<Shared>) -> Router {
    // Trailing-slash variants too: a connector URL ending in `/` would otherwise
    // hit the web UI and get 405 for POST.
    Router::new()
        .route("/mcp", post(mcp_post).get(mcp_get).delete(mcp_delete))
        .route("/mcp/", post(mcp_post).get(mcp_get).delete(mcp_delete))
        .route(
            "/mcp/{token}",
            post(mcp_post_path).get(mcp_get).delete(mcp_delete_path),
        )
        .route(
            "/mcp/{token}/",
            post(mcp_post_path).get(mcp_get).delete(mcp_delete_path),
        )
        .with_state(st)
}

// ------------------------------------------------------------------ MCP HTTP
//
// Shared with the full MindCrab app, which mounts [`mcp_routes`].

async fn mcp_info(State(st): St, headers: HeaderMap) -> Json<Value> {
    let host = headers
        .get(header::HOST)
        .and_then(|h| h.to_str().ok())
        .unwrap_or("localhost:3436");
    let proto = headers
        .get("x-forwarded-proto")
        .and_then(|h| h.to_str().ok())
        .unwrap_or("http");
    let base = format!("{proto}://{host}");
    Json(json!({
        "url": format!("{base}/mcp"),
        "url_with_token": format!("{base}/mcp/{}", st.cfg.mcp_token),
        "token": st.cfg.mcp_token,
        "read_only": st.cfg.mcp_read_only,
        "profile": st.cfg.mcp_profile.as_str(),
        "separate_token": st.cfg.mcp_token != st.base.cfg.web_token,
    }))
}

// ------------------------------------------------------------------ MCP

/// Main MCP token → full scope; otherwise a named connection's token.
async fn resolve_scope(st: &Arc<Shared>, token: &str) -> Option<(Scope, bool)> {
    if eq(token, &st.cfg.mcp_token) {
        return Some((
            Scope::full("default", st.cfg.mcp_read_only, false).with_profile(st.cfg.mcp_profile),
            false,
        ));
    }
    if !token.starts_with("mcc_") {
        return None;
    }
    let app = st.app.clone();
    let t = token.to_string();
    tokio::task::spawn_blocking(move || app.idx().connection_scope(&t).ok().flatten())
        .await
        .ok()
        .flatten()
        .map(|s| (s, true))
}

fn mcp_unauthorized() -> Response {
    let mut r = (
        StatusCode::UNAUTHORIZED,
        Json(json!({"error": "invalid or missing MCP token"})),
    )
        .into_response();
    r.headers_mut().insert(
        header::WWW_AUTHENTICATE,
        HeaderValue::from_static("Bearer realm=\"mindcrab\""),
    );
    r
}

/// Resolves the token of an MCP request (bearer header or `/mcp/{token}` path). A wrong
/// token is answered 401 (a 404 made MCP clients report "not implemented"); failures
/// are throttled per client.
// The error is a ready-made axum Response, returned straight to the client.
#[allow(clippy::result_large_err)]
async fn mcp_auth(
    st: &Arc<Shared>,
    ext: &Extensions,
    headers: &HeaderMap,
    token: Option<&str>,
) -> Result<(Scope, bool), Response> {
    let Some(token) = token.filter(|t| !t.is_empty()) else {
        return Err(mcp_unauthorized());
    };
    let who = client_key(ext, headers);
    st.mcp_limit.check(&who).map_err(too_many)?;
    if let Some(scope) = resolve_scope(st, token).await {
        return Ok(scope);
    }
    st.mcp_limit.fail(&who, token);
    tokio::time::sleep(Duration::from_millis(500)).await;
    Err(mcp_unauthorized())
}

async fn mcp_post(State(st): St, ext: Extensions, headers: HeaderMap, body: Bytes) -> Response {
    let auth = mcp_auth(&st, &ext, &headers, bearer(&headers)).await;
    match auth {
        Ok(scope) => {
            mcp_dispatch(
                st,
                &headers,
                body,
                scope,
                bearer(&headers).unwrap_or_default(),
            )
            .await
        }
        Err(r) => r,
    }
}

async fn mcp_post_path(
    State(st): St,
    Path(token): Path<String>,
    ext: Extensions,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let auth = mcp_auth(&st, &ext, &headers, Some(&token)).await;
    match auth {
        Ok(scope) => mcp_dispatch(st, &headers, body, scope, &token).await,
        Err(r) => r,
    }
}

/// The `MCP-Protocol-Version` (header or 2026-style `_meta`) of a non-`initialize`
/// request, when this server does not speak it.
fn unsupported_version(headers: &HeaderMap, msg: &Value) -> Option<String> {
    if msg.get("method").and_then(Value::as_str) == Some("initialize") {
        return None;
    }
    let header = headers
        .get("mcp-protocol-version")
        .map(|v| v.to_str().unwrap_or("?").trim().to_string());
    let meta = msg
        .pointer("/params/_meta/io.modelcontextprotocol~1protocolVersion")
        .and_then(Value::as_str)
        .map(str::to_string);
    [header, meta]
        .into_iter()
        .flatten()
        .find(|v| !mcp::SUPPORTED_VERSIONS.contains(&v.as_str()))
}

/// Where a session is kept: under its id and the token it was opened with, so an id is
/// worth nothing to another connection.
fn session_key(token: &str, sid: &str) -> String {
    hex::encode(Sha256::digest(format!("{sid}\n{token}")))
}

async fn mcp_dispatch(
    st: Arc<Shared>,
    headers: &HeaderMap,
    body: Bytes,
    (scope, named): (Scope, bool),
    token: &str,
) -> Response {
    let msg: Value = match serde_json::from_slice(&body) {
        Ok(v) => v,
        Err(e) => {
            return (
                StatusCode::BAD_REQUEST,
                Json(json!({"jsonrpc": "2.0", "id": null, "error": {"code": -32700, "message": format!("parse error: {e}")}})),
            )
                .into_response();
        }
    };
    // Spec (2025-06-18+): unsupported protocol version → 400. The plain JSON-RPC error
    // (not a 2026 "modern" one) tells dual-era clients to fall back to `initialize`.
    if let Some(v) = unsupported_version(headers, &msg) {
        let id = msg.get("id").cloned().unwrap_or(Value::Null);
        let message = format!(
            "unsupported MCP-Protocol-Version {v:?}; supported: {} (start with initialize)",
            mcp::SUPPORTED_VERSIONS.join(", ")
        );
        return (
            StatusCode::BAD_REQUEST,
            Json(
                json!({"jsonrpc": "2.0", "id": id, "error": {"code": -32600, "message": message}}),
            ),
        )
            .into_response();
    }
    let is_init = msg.get("method").and_then(Value::as_str) == Some("initialize");
    let sid_in = headers
        .get("mcp-session-id")
        .and_then(|h| h.to_str().ok())
        .map(|sid| session_key(token, sid));
    let fallback = headers
        .get(header::USER_AGENT)
        .and_then(|h| h.to_str().ok())
        .and_then(|ua| ua.split(['/', ' ']).next())
        .filter(|s| !s.is_empty())
        .unwrap_or("mcp")
        .to_lowercase();
    let client = sid_in
        .as_ref()
        .and_then(|key| {
            st.sessions
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .get(key)
                .cloned()
        })
        .unwrap_or(fallback);
    let app = st.app.clone();
    let result = tokio::task::spawn_blocking(move || {
        let mut session = Session::new(scope, named);
        session.client = client;
        let out = mcp::handle(&app, &mut session, msg);
        (out, session.client)
    })
    .await;
    let (out, client) = match result {
        Ok(r) => r,
        Err(e) => return crab_http::internal(e).into_response(),
    };

    let mut new_sid = None;
    if is_init {
        // The id only remembers the client's name; without one the session still works.
        let mut b = [0u8; 16];
        if getrandom::fill(&mut b).is_ok() {
            let sid = hex::encode(b);
            let mut map = st.sessions.lock().unwrap_or_else(|p| p.into_inner());
            if map.len() >= 2000
                && let Some(old) = map.keys().next().cloned()
            {
                map.remove(&old);
            }
            map.insert(session_key(token, &sid), client);
            new_sid = Some(sid);
        }
    }

    let mut resp = match out {
        Some(v) => Json(v).into_response(),
        None => StatusCode::ACCEPTED.into_response(),
    };
    if let Some(sid) = new_sid
        && let Ok(v) = HeaderValue::from_str(&sid)
    {
        resp.headers_mut().insert("mcp-session-id", v);
    }
    resp
}

async fn mcp_get() -> Response {
    // No server-initiated stream; clients fall back to plain request/response.
    let mut r = StatusCode::METHOD_NOT_ALLOWED.into_response();
    r.headers_mut()
        .insert(header::ALLOW, HeaderValue::from_static("POST, DELETE"));
    r
}

fn end_session(st: &Shared, headers: &HeaderMap, token: &str) -> Response {
    if let Some(sid) = headers.get("mcp-session-id").and_then(|h| h.to_str().ok()) {
        st.sessions
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .remove(&session_key(token, sid));
    }
    StatusCode::OK.into_response()
}

/// Session termination needs the same credentials as the requests of the session.
async fn mcp_delete(State(st): St, ext: Extensions, headers: HeaderMap) -> Response {
    let auth = mcp_auth(&st, &ext, &headers, bearer(&headers)).await;
    match auth {
        Ok(_) => end_session(&st, &headers, bearer(&headers).unwrap_or_default()),
        Err(r) => r,
    }
}

async fn mcp_delete_path(
    State(st): St,
    Path(token): Path<String>,
    ext: Extensions,
    headers: HeaderMap,
) -> Response {
    let auth = mcp_auth(&st, &ext, &headers, Some(&token)).await;
    match auth {
        Ok(_) => end_session(&st, &headers, &token),
        Err(r) => r,
    }
}

// ------------------------------------------------------------------ privacy & connections

async fn get_ai_ignore(State(st): St) -> ApiResult<Json<Value>> {
    run(&st, |app| {
        Ok(Json(json!({
            "text": app.ai_ignore_text()?,
            "hidden": app.ai_hidden_paths()?,
        })))
    })
    .await
}

#[derive(Deserialize)]
struct TextReq {
    text: String,
}

async fn put_ai_ignore(State(st): St, Json(r): Json<TextReq>) -> ApiResult<Json<Value>> {
    run(&st, move |app| {
        app.set_ai_ignore(&r.text)?;
        Ok(Json(json!({"ok": true, "hidden": app.ai_hidden_paths()?})))
    })
    .await
}

#[derive(Deserialize)]
struct ConnReq {
    name: String,
    #[serde(default)]
    read_only: bool,
    #[serde(default)]
    hidden: bool,
    #[serde(default)]
    review: bool,
    #[serde(default)]
    auto_capture: bool,
    profile: Option<String>,
    #[serde(default)]
    folders: Vec<String>,
}

fn conn_profile(r: &ConnReq) -> AResult<Profile> {
    match r.profile.as_deref().filter(|p| !p.trim().is_empty()) {
        Some(p) => Profile::parse(p).ok_or_else(|| {
            AppError::BadRequest("profile must be manual, review, smart or autonomous".into())
        }),
        None => Ok(Profile::from_flags(r.review, r.auto_capture)),
    }
}

async fn list_connections(State(st): St) -> ApiResult<Json<Value>> {
    run(&st, |app| {
        Ok(Json(json!({"connections": app.connections()? })))
    })
    .await
}

async fn create_connection(State(st): St, Json(r): Json<ConnReq>) -> ApiResult<Json<Value>> {
    run(&st, move |app| {
        let profile = conn_profile(&r)?;
        let (id, token) =
            app.create_connection(&r.name, r.read_only, r.hidden, profile, &r.folders)?;
        Ok(Json(json!({"id": id, "token": token})))
    })
    .await
}

async fn update_connection(
    State(st): St,
    Path(id): Path<i64>,
    Json(r): Json<ConnReq>,
) -> ApiResult<Json<Value>> {
    run(&st, move |app| {
        let profile = conn_profile(&r)?;
        app.update_connection(id, &r.name, r.read_only, r.hidden, profile, &r.folders)?;
        Ok(Json(json!({"ok": true})))
    })
    .await
}

async fn delete_connection(State(st): St, Path(id): Path<i64>) -> ApiResult<Json<Value>> {
    run(&st, move |app| {
        app.delete_connection(id)?;
        Ok(Json(json!({"ok": true})))
    })
    .await
}

// ------------------------------------------------------------------ activity & review

#[derive(Deserialize)]
struct ActivityQ {
    #[serde(default)]
    ai: bool,
    before: Option<i64>,
    #[serde(default = "default_limit")]
    limit: usize,
}

fn default_limit() -> usize {
    60
}

async fn activity(State(st): St, Query(q): Query<ActivityQ>) -> ApiResult<Json<Value>> {
    run(&st, move |app| {
        Ok(Json(
            json!({"activity": app.activity(q.ai, q.before, q.limit)?}),
        ))
    })
    .await
}

async fn activity_diff(State(st): St, Path(id): Path<i64>) -> ApiResult<Json<Value>> {
    run(&st, move |app| Ok(Json(app.activity_diff(id)?))).await
}

async fn activity_undo(State(st): St, Path(id): Path<i64>) -> ApiResult<Json<Value>> {
    run(&st, move |app| {
        Ok(Json(json!({"path": app.undo_activity(id, "intcrab")?})))
    })
    .await
}

async fn pending(State(st): St) -> ApiResult<Json<Value>> {
    run(&st, |app| {
        Ok(Json(json!({"pending": app.pending_facts()? })))
    })
    .await
}

#[derive(Deserialize, Default)]
struct ApproveReq {
    fact: Option<String>,
    topic: Option<String>,
    #[serde(default)]
    replace: bool,
}

async fn pending_approve(
    State(st): St,
    Path(id): Path<i64>,
    Json(r): Json<ApproveReq>,
) -> ApiResult<Json<Value>> {
    run(&st, move |app| {
        Ok(Json(
            serde_json::to_value(app.approve_fact(
                id,
                r.fact.as_deref(),
                r.topic.as_deref(),
                r.replace,
            )?)
            .unwrap(),
        ))
    })
    .await
}

async fn pending_reject(State(st): St, Path(id): Path<i64>) -> ApiResult<Json<Value>> {
    run(&st, move |app| {
        app.reject_fact(id)?;
        Ok(Json(json!({"ok": true})))
    })
    .await
}

async fn memory_review(State(st): St) -> ApiResult<Json<Value>> {
    run(&st, |app| Ok(Json(app.memory_review(None)?))).await
}

#[derive(Deserialize)]
struct LineReq {
    path: String,
    line: usize,
    raw: String,
}

async fn remove_line(State(st): St, Json(r): Json<LineReq>) -> ApiResult<Json<Value>> {
    run(&st, move |app| {
        Ok(Json(
            serde_json::to_value(app.remove_line(&r.path, r.line, &r.raw, "intcrab")?).unwrap(),
        ))
    })
    .await
}

#[derive(Deserialize, Default)]
struct ArchiveReq {
    reason: Option<String>,
}

async fn memory_archive(
    State(st): St,
    Path(id): Path<String>,
    Json(r): Json<ArchiveReq>,
) -> ApiResult<Json<Value>> {
    run(&st, move |app| {
        let out = app.archive_record(&id, r.reason.as_deref(), None, Profile::Manual, "intcrab")?;
        Ok(Json(json!({"ok": true, "result": format!("{out:?}")})))
    })
    .await
}

async fn memory_confirm(State(st): St, Path(id): Path<String>) -> ApiResult<Json<Value>> {
    run(&st, move |app| {
        app.confirm_record(&id, "intcrab")?;
        Ok(Json(json!({"ok": true})))
    })
    .await
}

// ------------------------------------------------------------------ semantic search

async fn embed_status(State(st): St) -> ApiResult<Json<Value>> {
    run(&st, |app| Ok(Json(app.embed_status()))).await
}

#[derive(Deserialize)]
struct RelatedQ {
    path: String,
    #[serde(default = "default_related")]
    limit: usize,
}

fn default_related() -> usize {
    8
}

async fn related(State(st): St, Query(q): Query<RelatedQ>) -> ApiResult<Json<Value>> {
    run(&st, move |app| {
        Ok(Json(
            json!({"related": app.related(&q.path, q.limit.clamp(1, 100))?}),
        ))
    })
    .await
}

#[derive(Deserialize)]
struct SearchQ {
    q: String,
    #[serde(default = "default_search_limit")]
    limit: usize,
    #[serde(default = "default_mode")]
    mode: String,
}

fn default_search_limit() -> usize {
    20
}
fn default_mode() -> String {
    "auto".into()
}

async fn search(State(st): St, Query(q): Query<SearchQ>) -> ApiResult<Json<Value>> {
    run(&st, move |app| {
        Ok(Json(
            serde_json::to_value(app.search(&q.q, q.limit.clamp(1, 200), &q.mode)?).unwrap(),
        ))
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_session_belongs_to_its_token() {
        assert_eq!(session_key("a", "s"), session_key("a", "s"));
        assert_ne!(session_key("a", "s"), session_key("b", "s"));
        assert_ne!(session_key("a", "s"), session_key("a", "t"));
    }

    #[test]
    fn protocol_version_header() {
        let mut h = HeaderMap::new();
        let list = json!({"jsonrpc": "2.0", "id": 1, "method": "tools/list"});
        assert_eq!(unsupported_version(&h, &list), None);
        h.insert(
            "mcp-protocol-version",
            HeaderValue::from_static("2025-06-18"),
        );
        assert_eq!(unsupported_version(&h, &list), None);
        h.insert(
            "mcp-protocol-version",
            HeaderValue::from_static("2026-07-28"),
        );
        assert_eq!(
            unsupported_version(&h, &list).as_deref(),
            Some("2026-07-28")
        );
        let init = json!({"jsonrpc": "2.0", "id": 1, "method": "initialize"});
        assert_eq!(unsupported_version(&h, &init), None);
        let modern = json!({"jsonrpc": "2.0", "id": 1, "method": "server/discover",
            "params": {"_meta": {"io.modelcontextprotocol/protocolVersion": "2026-07-28"}}});
        assert!(unsupported_version(&HeaderMap::new(), &modern).is_some());
    }
}
