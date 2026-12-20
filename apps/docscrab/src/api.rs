//! REST endpoints for the Docs-style features, the live event stream, HTML
//! artifacts and public share links.
//!
//! Generic over [`Host`], so the full MindCrab app and the standalone DocsCrab binary
//! mount the very same handlers.

use axum::extract::{Path, Query, State};
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::sse::{Event, KeepAlive, Sse};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use crab_collab::docs::DocsExt;
use crab_core::AppError;
use crab_http::{ApiError, ApiResult, Host, run};
use serde::Deserialize;
use serde_json::{Value, json};
use std::sync::Arc;

/// CSP for user HTML (artifacts, ```html blocks): anything goes inside, but the page
/// runs in an opaque origin, so it can't read the session cookie or call the API.
const SANDBOX_CSP: &str = "sandbox allow-scripts allow-popups allow-popups-to-escape-sandbox allow-forms allow-modals allow-downloads; \
default-src * data: blob: 'unsafe-inline' 'unsafe-eval'; frame-ancestors 'self'";

pub fn routes<S: Host>() -> Router<Arc<S>> {
    Router::new()
        .route("/comments", get(comments::<S>).post(add_comment::<S>))
        .route(
            "/comments/{id}",
            axum::routing::put(edit_comment::<S>).delete(delete_comment::<S>),
        )
        .route("/comments/{id}/resolve", post(resolve_comment::<S>))
        .route("/comments/{id}/react", post(react::<S>))
        .route(
            "/suggestions",
            get(suggestions::<S>).post(add_suggestion::<S>),
        )
        .route("/suggestions/{id}/accept", post(accept_suggestion::<S>))
        .route("/suggestions/{id}/reject", post(reject_suggestion::<S>))
        .route("/table", get(get_tables::<S>).post(update_table::<S>))
        .route("/section", post(edit_section::<S>))
        .route("/outline", get(outline::<S>))
        .route("/doc-meta", get(doc_meta::<S>))
        .route("/artifact", post(write_artifact::<S>))
        .route("/artifact/{*path}", get(artifact::<S>))
        .route("/shares", get(shares::<S>).post(create_share::<S>))
        .route("/shares/{token}", axum::routing::delete(delete_share::<S>))
        .route("/export", get(export::<S>))
}

/// The live event stream. Separate from [`routes`] because the standalone apps get it
/// from `crab_http::mount_api`.
pub fn event_routes<S: Host>() -> Router<Arc<S>> {
    Router::new().route("/events", get(events::<S>))
}

/// Public routes (no login): share links.
pub fn public_routes<S: Host>() -> Router<Arc<S>> {
    Router::new()
        .route("/s/{token}", get(share_page::<S>))
        .route("/s/{token}/file/{*path}", get(share_file::<S>))
}

#[derive(Deserialize)]
struct PathQ {
    path: String,
}

fn ok() -> Json<Value> {
    Json(json!({"ok": true}))
}

// ------------------------------------------------------------------ live events

async fn events<S: Host>(
    State(st): State<Arc<S>>,
) -> Sse<impl futures_util::Stream<Item = Result<Event, std::convert::Infallible>>> {
    use tokio::sync::broadcast::error::RecvError;
    let rx = st.core().events.subscribe();
    let stream = futures_util::stream::unfold(rx, |mut rx| async move {
        match rx.recv().await {
            Ok(msg) => Some((Ok(Event::default().data(msg)), rx)),
            // Too slow a reader: tell it to reload everything.
            Err(RecvError::Lagged(_)) => {
                Some((Ok(Event::default().data(r#"{"type":"sync"}"#)), rx))
            }
            Err(RecvError::Closed) => None,
        }
    });
    let hello =
        futures_util::stream::once(async { Ok(Event::default().data(r#"{"type":"hello"}"#)) });
    use futures_util::StreamExt;
    Sse::new(hello.chain(stream))
        .keep_alive(KeepAlive::new().interval(std::time::Duration::from_secs(25)))
}

// ------------------------------------------------------------------ comments

#[derive(Deserialize)]
struct CommentsQ {
    path: String,
    #[serde(default)]
    resolved: Option<String>,
}

async fn comments<S: Host>(
    State(st): State<Arc<S>>,
    Query(q): Query<CommentsQ>,
) -> ApiResult<Json<Value>> {
    run(st.core(), move |app| {
        let all = q
            .resolved
            .as_deref()
            .is_some_and(|v| v == "1" || v == "true");
        Ok(Json(json!({"comments": app.list_comments(&q.path, all)?})))
    })
    .await
}

#[derive(Deserialize)]
struct CommentReq {
    #[serde(default)]
    path: String,
    parent: Option<i64>,
    #[serde(default)]
    quote: String,
    #[serde(default)]
    prefix: String,
    #[serde(default)]
    suffix: String,
    body: String,
}

async fn add_comment<S: Host>(
    State(st): State<Arc<S>>,
    Json(r): Json<CommentReq>,
) -> ApiResult<Json<Value>> {
    run(st.core(), move |app| {
        let c = app.add_comment(
            &r.path, r.parent, &r.quote, &r.prefix, &r.suffix, &r.body, "web",
        )?;
        Ok(Json(serde_json::to_value(c).unwrap()))
    })
    .await
}

#[derive(Deserialize)]
struct BodyReq {
    body: String,
}

async fn edit_comment<S: Host>(
    State(st): State<Arc<S>>,
    Path(id): Path<i64>,
    Json(r): Json<BodyReq>,
) -> ApiResult<Json<Value>> {
    run(st.core(), move |app| {
        app.edit_comment(id, &r.body, "web")?;
        Ok(ok())
    })
    .await
}

async fn delete_comment<S: Host>(
    State(st): State<Arc<S>>,
    Path(id): Path<i64>,
) -> ApiResult<Json<Value>> {
    run(st.core(), move |app| {
        app.delete_comment(id, "web")?;
        Ok(ok())
    })
    .await
}

#[derive(Deserialize)]
struct ResolveReq {
    #[serde(default = "yes")]
    resolved: bool,
}

fn yes() -> bool {
    true
}

async fn resolve_comment<S: Host>(
    State(st): State<Arc<S>>,
    Path(id): Path<i64>,
    body: Option<Json<ResolveReq>>,
) -> ApiResult<Json<Value>> {
    let resolved = body.map(|b| b.0.resolved).unwrap_or(true);
    run(st.core(), move |app| {
        app.resolve_comment(id, resolved, "web")?;
        Ok(ok())
    })
    .await
}

#[derive(Deserialize)]
struct ReactReq {
    emoji: String,
}

async fn react<S: Host>(
    State(st): State<Arc<S>>,
    Path(id): Path<i64>,
    Json(r): Json<ReactReq>,
) -> ApiResult<Json<Value>> {
    run(st.core(), move |app| {
        Ok(Json(json!({"on": app.react(id, &r.emoji, "web")?})))
    })
    .await
}

// ------------------------------------------------------------------ suggestions

#[derive(Deserialize)]
struct SuggestQ {
    path: Option<String>,
    #[serde(default)]
    all: Option<String>,
}

async fn suggestions<S: Host>(
    State(st): State<Arc<S>>,
    Query(q): Query<SuggestQ>,
) -> ApiResult<Json<Value>> {
    run(st.core(), move |app| {
        let pending = !q.all.as_deref().is_some_and(|v| v == "1" || v == "true");
        let path = q.path.filter(|p| !p.is_empty());
        Ok(Json(
            json!({"suggestions": app.list_suggestions(path.as_deref(), pending)?}),
        ))
    })
    .await
}

#[derive(Deserialize)]
struct SuggestReq {
    path: String,
    old: String,
    new: String,
    #[serde(default)]
    reason: String,
}

async fn add_suggestion<S: Host>(
    State(st): State<Arc<S>>,
    Json(r): Json<SuggestReq>,
) -> ApiResult<Json<Value>> {
    run(st.core(), move |app| {
        Ok(Json(
            serde_json::to_value(app.suggest(&r.path, &r.old, &r.new, &r.reason, "web")?).unwrap(),
        ))
    })
    .await
}

async fn accept_suggestion<S: Host>(
    State(st): State<Arc<S>>,
    Path(id): Path<i64>,
) -> ApiResult<Json<Value>> {
    run(st.core(), move |app| {
        let w = app.decide_suggestion(id, true, "web")?;
        Ok(Json(json!({"ok": true, "write": w})))
    })
    .await
}

async fn reject_suggestion<S: Host>(
    State(st): State<Arc<S>>,
    Path(id): Path<i64>,
) -> ApiResult<Json<Value>> {
    run(st.core(), move |app| {
        app.decide_suggestion(id, false, "web")?;
        Ok(ok())
    })
    .await
}

// ------------------------------------------------------------------ tables, sections

async fn get_tables<S: Host>(
    State(st): State<Arc<S>>,
    Query(q): Query<PathQ>,
) -> ApiResult<Json<Value>> {
    run(st.core(), move |app| {
        let (path, hash, t) = app.tables(&q.path)?;
        let t: Vec<Value> = t.iter().map(|t| t.to_json()).collect();
        Ok(Json(json!({"path": path, "hash": hash, "tables": t})))
    })
    .await
}

#[derive(Deserialize)]
struct TableReq {
    path: String,
    table: Option<String>,
    ops: Vec<Value>,
    expected_hash: Option<String>,
}

async fn update_table<S: Host>(
    State(st): State<Arc<S>>,
    Json(r): Json<TableReq>,
) -> ApiResult<Json<Value>> {
    run(st.core(), move |app| {
        let (w, t) = app.update_table(
            &r.path,
            r.table.as_deref(),
            &r.ops,
            r.expected_hash.as_deref(),
            "web",
        )?;
        Ok(Json(
            json!({"path": w.path, "hash": w.hash, "table": t.to_json()}),
        ))
    })
    .await
}

#[derive(Deserialize)]
struct SectionReq {
    path: String,
    heading: String,
    action: String,
    #[serde(default)]
    text: String,
    expected_hash: Option<String>,
}

async fn edit_section<S: Host>(
    State(st): State<Arc<S>>,
    Json(r): Json<SectionReq>,
) -> ApiResult<Json<Value>> {
    run(st.core(), move |app| {
        let w = app.edit_section(
            &r.path,
            &r.heading,
            &r.action,
            &r.text,
            r.expected_hash.as_deref(),
            "web",
        )?;
        Ok(Json(serde_json::to_value(w).unwrap()))
    })
    .await
}

async fn outline<S: Host>(
    State(st): State<Arc<S>>,
    Query(q): Query<PathQ>,
) -> ApiResult<Json<Value>> {
    run(st.core(), move |app| {
        let n = app.read_note(&q.path)?;
        let o: Vec<Value> = crab_collab::docs::outline(&n.content)
            .into_iter()
            .map(|(line, level, text)| json!({"line": line, "level": level, "text": text}))
            .collect();
        Ok(Json(json!({"outline": o})))
    })
    .await
}

async fn doc_meta<S: Host>(
    State(st): State<Arc<S>>,
    Query(q): Query<PathQ>,
) -> ApiResult<Json<Value>> {
    run(st.core(), move |app| Ok(Json(app.doc_meta(&q.path)?))).await
}

// ------------------------------------------------------------------ artifacts

#[derive(Deserialize)]
struct ArtifactReq {
    path: String,
    html: String,
}

async fn write_artifact<S: Host>(
    State(st): State<Arc<S>>,
    Json(r): Json<ArtifactReq>,
) -> ApiResult<Json<Value>> {
    run(st.core(), move |app| {
        Ok(Json(
            json!({"path": app.write_artifact(&r.path, &r.html, "web")?}),
        ))
    })
    .await
}

fn sandboxed(body: Vec<u8>) -> Response {
    let mut r = Response::new(axum::body::Body::from(body));
    let h = r.headers_mut();
    h.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("text/html; charset=utf-8"),
    );
    h.insert(
        header::CONTENT_SECURITY_POLICY,
        HeaderValue::from_static(SANDBOX_CSP),
    );
    h.insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("private, no-cache"),
    );
    h.insert(
        "x-content-type-options",
        HeaderValue::from_static("nosniff"),
    );
    h.insert(
        header::REFERRER_POLICY,
        HeaderValue::from_static("no-referrer"),
    );
    r
}

/// An HTML file of the vault, served sandboxed for an `<iframe>`.
async fn artifact<S: Host>(
    State(st): State<Arc<S>>,
    Path(path): Path<String>,
) -> ApiResult<Response> {
    let lower = path.to_lowercase();
    if !lower.ends_with(".html") && !lower.ends_with(".htm") {
        return Err(ApiError(StatusCode::NOT_FOUND, "not an HTML file".into()));
    }
    let bytes = run(st.core(), move |app| app.read_file(&path)).await?;
    Ok(sandboxed(bytes))
}

// ------------------------------------------------------------------ shares

#[derive(Deserialize)]
struct SharesQ {
    path: Option<String>,
}

async fn shares<S: Host>(
    State(st): State<Arc<S>>,
    Query(q): Query<SharesQ>,
) -> ApiResult<Json<Value>> {
    run(st.core(), move |app| {
        Ok(Json(json!({"shares": app.shares(q.path.as_deref())?})))
    })
    .await
}

#[derive(Deserialize)]
struct ShareReq {
    path: String,
    days: Option<i64>,
}

async fn create_share<S: Host>(
    State(st): State<Arc<S>>,
    Json(r): Json<ShareReq>,
) -> ApiResult<Json<Value>> {
    run(st.core(), move |app| {
        Ok(Json(
            serde_json::to_value(app.create_share(&r.path, r.days)?).unwrap(),
        ))
    })
    .await
}

async fn delete_share<S: Host>(
    State(st): State<Arc<S>>,
    Path(token): Path<String>,
) -> ApiResult<Json<Value>> {
    run(st.core(), move |app| {
        app.delete_share(&token)?;
        Ok(ok())
    })
    .await
}

fn not_found_page() -> Response {
    (
        StatusCode::NOT_FOUND,
        [(header::CONTENT_TYPE, "text/html; charset=utf-8")],
        "<!doctype html><meta name=viewport content='width=device-width'><title>MindCrab</title><p style='font:16px system-ui;margin:3em;text-align:center'>This link doesn't exist or has expired.</p>",
    )
        .into_response()
}

async fn share_page<S: Host>(State(st): State<Arc<S>>, Path(token): Path<String>) -> Response {
    let t = token.clone();
    match run(st.core(), move |app| app.shared_note(&t)).await {
        Ok((_, title, html)) => {
            let page = crate::export::share_page(&title, &html, &token);
            let mut r = Response::new(axum::body::Body::from(page));
            let h = r.headers_mut();
            h.insert(
                header::CONTENT_TYPE,
                HeaderValue::from_static("text/html; charset=utf-8"),
            );
            h.insert(
                header::CONTENT_SECURITY_POLICY,
                HeaderValue::from_static(
                    "default-src 'self'; img-src 'self' data: https:; media-src 'self' https:; style-src 'self' 'unsafe-inline'; \
                     script-src 'self'; font-src 'self' data:; frame-src 'self' https:; frame-ancestors 'none'; base-uri 'none'; form-action 'none'",
                ),
            );
            h.insert(
                header::REFERRER_POLICY,
                HeaderValue::from_static("no-referrer"),
            );
            h.insert("x-robots-tag", HeaderValue::from_static("noindex"));
            h.insert(
                header::CACHE_CONTROL,
                HeaderValue::from_static("private, no-cache"),
            );
            r
        }
        Err(_) => not_found_page(),
    }
}

/// A file linked from a shared note (images, attachments, artifacts) — only those.
async fn share_file<S: Host>(
    State(st): State<Arc<S>>,
    Path((token, path)): Path<(String, String)>,
) -> Response {
    let p = path.clone();
    let res = run(st.core(), move |app| {
        let (_, _, html) = app.shared_note(&token)?;
        let enc = crab_core::render::url_encode(&p);
        if !html.contains(&format!("/api/file/{enc}"))
            && !html.contains(&format!("/api/artifact/{enc}"))
        {
            return Err(AppError::NotFound("not found".into()));
        }
        app.read_file(&p)
    })
    .await;
    match res {
        Ok(bytes) => {
            let lower = path.to_lowercase();
            if lower.ends_with(".html") || lower.ends_with(".htm") {
                return sandboxed(bytes);
            }
            let mime = mime_guess::from_path(&path).first_or_octet_stream();
            let safe = mime.type_() == mime_guess::mime::IMAGE && mime.subtype() != "svg"
                || mime.type_() == mime_guess::mime::VIDEO
                || mime.type_() == mime_guess::mime::AUDIO
                || mime == mime_guess::mime::APPLICATION_PDF;
            let ct = if safe {
                mime.essence_str().to_string()
            } else {
                "application/octet-stream".into()
            };
            let mut r = Response::new(axum::body::Body::from(bytes));
            let h = r.headers_mut();
            h.insert(
                header::CONTENT_TYPE,
                HeaderValue::from_str(&ct)
                    .unwrap_or(HeaderValue::from_static("application/octet-stream")),
            );
            h.insert(
                "x-content-type-options",
                HeaderValue::from_static("nosniff"),
            );
            h.insert(
                header::CONTENT_SECURITY_POLICY,
                HeaderValue::from_static("sandbox; default-src 'none'"),
            );
            if !safe {
                h.insert(
                    header::CONTENT_DISPOSITION,
                    HeaderValue::from_static("attachment"),
                );
            }
            r
        }
        Err(_) => not_found_page(),
    }
}

// ------------------------------------------------------------------ export

#[derive(Deserialize)]
struct ExportQ {
    path: String,
    format: String,
}

async fn export<S: Host>(
    State(st): State<Arc<S>>,
    Query(q): Query<ExportQ>,
) -> ApiResult<Response> {
    let fmt = q.format.clone();
    let (name, bytes, mime) = run(st.core(), move |app| {
        let n = app.read_note(&q.path)?;
        let stem = crab_core::note::stem(&n.path).to_string();
        Ok(match q.format.as_str() {
            "md" => (
                format!("{stem}.md"),
                n.content.into_bytes(),
                "text/markdown; charset=utf-8",
            ),
            "html" => {
                let html = app.render(&n.path, &n.content)?;
                (
                    format!("{stem}.html"),
                    crate::export::standalone_html(app, &n.title, &html).into_bytes(),
                    "text/html; charset=utf-8",
                )
            }
            "docx" => (
                format!("{stem}.docx"),
                crate::export::docx(app, &n.path, &n.content).map_err(AppError::Other)?,
                "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
            ),
            other => {
                return Err(AppError::BadRequest(format!(
                    "unknown format '{other}' (md, html, docx)"
                )));
            }
        })
    })
    .await?;
    let mut r = Response::new(axum::body::Body::from(bytes));
    let h = r.headers_mut();
    h.insert(header::CONTENT_TYPE, HeaderValue::from_static(mime));
    let ascii: String = name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || " .-_".contains(c) {
                c
            } else {
                '_'
            }
        })
        .collect();
    let disp = format!(
        "attachment; filename=\"{ascii}\"; filename*=UTF-8''{}",
        crab_core::render::url_encode(&name)
    );
    if let Ok(v) = HeaderValue::from_str(&disp) {
        h.insert(header::CONTENT_DISPOSITION, v);
    }
    if fmt == "html" {
        h.insert(
            header::CONTENT_SECURITY_POLICY,
            HeaderValue::from_static("sandbox"),
        );
    }
    Ok(r)
}
