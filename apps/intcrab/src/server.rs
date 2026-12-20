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
    ApiError, ApiResult, AppLinks, BaseState, HttpConfig, Limiter, bearer, client_key, eq,
    mount_api, too_many,
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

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
    tokio::task::spawn_blocking(move || f(&app))
        .await
        .map_err(|e| ApiError(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?
        .map_err(ApiError::from)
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
    let mcp = Router::new()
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
        .with_state(st);

    crab_http::finish_router(
        Router::new()
            .nest("/api", api)
            .merge(mcp)
            .merge(crab_http::assets::routes::<A>()),
        crab_core::vault::MAX_FILE_BYTES + 1024 * 1024,
    )
}

// ------------------------------------------------------------------ MCP HTTP

async fn mcp_info(State(st): St, headers: HeaderMap) -> Json<Value> {
    let host = headers
        .get(header::HOST)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("your-server");
    let proto = headers
        .get("x-forwarded-proto")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("http");
    let base = format!("{proto}://{host}");
    Json(json!({
        "endpoint": format!("{base}/mcp"),
        "connector_url": format!("{base}/mcp/{}", st.cfg.mcp_token),
        "token": st.cfg.mcp_token,
        "read_only": st.cfg.mcp_read_only,
        "profile": st.cfg.mcp_profile.as_str(),
    }))
}

async fn resolve_scope(st: &Arc<Shared>, token: &str) -> Option<(Scope, bool)> {
    if eq(token, &st.cfg.mcp_token) {
        return Some((
            Scope::full("main", st.cfg.mcp_read_only, false).with_profile(st.cfg.mcp_profile),
            true,
        ));
    }
    let tok = token.to_string();
    let app = st.app.clone();
    tokio::task::spawn_blocking(move || app.idx().connection_scope(&tok).ok().flatten())
        .await
        .ok()
        .flatten()
        .map(|s| (s, false))
}

fn mcp_unauthorized() -> Response {
    let mut r = (
        StatusCode::UNAUTHORIZED,
        Json(json!({"jsonrpc":"2.0","error":{"code":-32001,"message":"invalid or missing MCP token"}})),
    )
        .into_response();
    r.headers_mut()
        .insert(header::WWW_AUTHENTICATE, HeaderValue::from_static("Bearer"));
    r
}

async fn mcp_auth(
    st: &Arc<Shared>,
    ext: &Extensions,
    headers: &HeaderMap,
    path_token: Option<&str>,
) -> Result<(Scope, bool), Box<Response>> {
    let who = client_key(ext, headers);
    if let Err(wait) = st.mcp_limit.check(&who) {
        return Err(Box::new(too_many(wait)));
    }
    let Some(token) = path_token.or_else(|| bearer(headers)) else {
        return Err(Box::new(mcp_unauthorized()));
    };
    match resolve_scope(st, token).await {
        Some(ok) => {
            st.mcp_limit.clear(&who);
            Ok(ok)
        }
        None => {
            st.mcp_limit.fail(&who, token);
            Err(Box::new(mcp_unauthorized()))
        }
    }
}

async fn mcp_post(State(st): St, ext: Extensions, headers: HeaderMap, body: Bytes) -> Response {
    let (scope, _) = match mcp_auth(&st, &ext, &headers, None).await {
        Ok(s) => s,
        Err(r) => return *r,
    };
    mcp_dispatch(st, scope, headers, body).await
}

async fn mcp_post_path(
    State(st): St,
    Path(token): Path<String>,
    ext: Extensions,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let (scope, _) = match mcp_auth(&st, &ext, &headers, Some(&token)).await {
        Ok(s) => s,
        Err(r) => return *r,
    };
    mcp_dispatch(st, scope, headers, body).await
}

async fn mcp_dispatch(st: Arc<Shared>, scope: Scope, headers: HeaderMap, body: Bytes) -> Response {
    let msg: Value = match serde_json::from_slice(&body) {
        Ok(v) => v,
        Err(e) => {
            return (
                StatusCode::BAD_REQUEST,
                Json(json!({"jsonrpc":"2.0","id":null,"error":{"code":-32700,"message":format!("parse error: {e}")}})),
            )
                .into_response();
        }
    };
    let sid_in = headers
        .get("mcp-session-id")
        .and_then(|v| v.to_str().ok())
        .map(String::from);
    let mut sid_out = sid_in.clone();
    let is_init = msg.get("method").and_then(Value::as_str) == Some("initialize");
    let client = if let Some(sid) = &sid_in {
        st.sessions
            .lock()
            .unwrap()
            .get(sid)
            .cloned()
            .unwrap_or_else(|| "http".into())
    } else {
        "http".into()
    };
    let mut session = Session::new(scope, true);
    session.client = client;
    let app = st.app.clone();
    let (reply, new_client) = tokio::task::spawn_blocking(move || {
        let r = mcp::handle(&app, &mut session, msg);
        (r, session.client)
    })
    .await
    .unwrap_or((None, "http".into()));
    if is_init && reply.is_some() {
        let mut b = [0u8; 16];
        let _ = getrandom::fill(&mut b);
        let sid = hex::encode(b);
        let mut map = st.sessions.lock().unwrap();
        if map.len() > 2048 {
            map.clear();
        }
        map.insert(sid.clone(), new_client);
        sid_out = Some(sid);
    }
    let Some(r) = reply else {
        return StatusCode::ACCEPTED.into_response();
    };
    let mut resp = (StatusCode::OK, Json(r)).into_response();
    if let Some(sid) = sid_out
        && let Ok(hv) = HeaderValue::from_str(&sid)
    {
        resp.headers_mut().insert("mcp-session-id", hv);
    }
    resp
}

async fn mcp_get() -> Response {
    StatusCode::METHOD_NOT_ALLOWED.into_response()
}

async fn mcp_delete(State(st): St, ext: Extensions, headers: HeaderMap) -> Response {
    if let Err(r) = mcp_auth(&st, &ext, &headers, None).await {
        return *r;
    }
    if let Some(sid) = headers.get("mcp-session-id").and_then(|v| v.to_str().ok()) {
        st.sessions.lock().unwrap().remove(sid);
    }
    StatusCode::OK.into_response()
}

async fn mcp_delete_path(
    State(st): St,
    Path(token): Path<String>,
    ext: Extensions,
    headers: HeaderMap,
) -> Response {
    if let Err(r) = mcp_auth(&st, &ext, &headers, Some(&token)).await {
        return *r;
    }
    if let Some(sid) = headers.get("mcp-session-id").and_then(|v| v.to_str().ok()) {
        st.sessions.lock().unwrap().remove(sid);
    }
    StatusCode::OK.into_response()
}

// ------------------------------------------------------------------ privacy & connections

async fn get_ai_ignore(State(st): St) -> ApiResult<Json<Value>> {
    run(&st, |app| {
        Ok(Json(json!({
            "text": app.ai_ignore_text(),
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
        let (id, token) = app.create_connection(&r.name, r.read_only, profile, &r.folders)?;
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
        app.update_connection(id, &r.name, r.read_only, profile, &r.folders)?;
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
        Ok(Json(json!({"related": app.related(&q.path, q.limit)?})))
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
            serde_json::to_value(app.search(&q.q, q.limit, &q.mode)?).unwrap(),
        ))
    })
    .await
}
