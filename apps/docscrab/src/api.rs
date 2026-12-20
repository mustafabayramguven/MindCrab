use axum::extract::{Path, Query, State};
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use crab_collab::CollabExt;
use crab_collab::docs::{self, DocsExt};
use crab_core::{App, AppError};
use crab_formats::bases;
use crab_http::{ApiError, ApiResult, BaseState, run};
use serde::Deserialize;
use serde_json::{Value, json};
use std::sync::Arc;

const SANDBOX_CSP: &str = "sandbox allow-scripts allow-popups allow-popups-to-escape-sandbox allow-forms allow-modals allow-downloads; \
default-src * data: blob: 'unsafe-inline' 'unsafe-eval'; frame-ancestors 'self'";

#[derive(Deserialize)]
pub struct PathQ {
    pub path: String,
}

fn ok() -> Json<Value> {
    Json(json!({"ok": true}))
}

pub fn routes(base: Arc<BaseState>) -> Router {
    Router::new()
        .route("/notes", get(notes))
        .route("/note", get(get_note))
        .route("/comments", get(comments).post(add_comment))
        .route(
            "/comments/{id}",
            axum::routing::put(edit_comment).delete(delete_comment),
        )
        .route("/comments/{id}/resolve", post(resolve_comment))
        .route("/comments/{id}/react", post(react))
        .route("/suggestions", get(suggestions).post(add_suggestion))
        .route("/suggestions/{id}/accept", post(accept_suggestion))
        .route("/suggestions/{id}/reject", post(reject_suggestion))
        .route("/table", get(get_tables).post(update_table))
        .route("/section", post(edit_section))
        .route("/outline", get(outline))
        .route("/doc-meta", get(doc_meta))
        .route("/artifact", post(write_artifact))
        .route("/artifact/{*path}", get(artifact))
        .route("/shares", get(shares).post(create_share))
        .route("/shares/{token}", axum::routing::delete(delete_share))
        .route("/export", get(export))
        .route("/base", post(base_query))
        .with_state(base)
}

pub fn public_routes(base: Arc<BaseState>) -> Router {
    Router::new()
        .route("/s/{token}", get(share_page))
        .route("/s/{token}/file/{*path}", get(share_file))
        .with_state(base)
}

pub fn run_base_query(app: &App, spec: &bases::Spec) -> crab_core::AResult<bases::BaseResult> {
    let (metas, tags) = {
        let idx = app.idx();
        (idx.all_meta()?, idx.tags_by_path()?)
    };
    let folder = spec
        .from
        .as_deref()
        .map(|f| f.trim_matches('/'))
        .filter(|f| !f.is_empty())
        .map(|f| format!("{f}/"));
    let tag = spec
        .tag
        .as_deref()
        .map(|t| t.trim_start_matches('#').to_lowercase());
    let tag_prefix = tag.as_ref().map(|t| format!("{t}/"));
    let empty = Vec::new();
    let parsed: Vec<(String, String, serde_json::Map<String, Value>, i64)> = metas
        .into_iter()
        .filter(|(p, ..)| folder.as_ref().is_none_or(|f| p.starts_with(f.as_str())))
        .filter(|(p, ..)| {
            tag.as_ref().zip(tag_prefix.as_ref()).is_none_or(|(t, tp)| {
                tags.get(p)
                    .unwrap_or(&empty)
                    .iter()
                    .any(|x| x == t || x.starts_with(tp.as_str()))
            })
        })
        .map(|(p, t, fm, m, _)| (p, t, serde_json::from_str(&fm).unwrap_or_default(), m))
        .collect();
    let rows: Vec<bases::Row> = parsed
        .iter()
        .map(|(p, t, fm, m)| bases::Row {
            path: p,
            title: t,
            mtime: *m,
            tags: tags.get(p).unwrap_or(&empty),
            fm,
        })
        .collect();
    bases::run(spec, &rows).map_err(AppError::BadRequest)
}

async fn notes(State(st): State<Arc<BaseState>>) -> ApiResult<Json<Value>> {
    run(&st.app, |app| {
        Ok(Json(
            json!({ "notes": app.idx().list(None, false, 100_000)? }),
        ))
    })
    .await
}

async fn get_note(
    State(st): State<Arc<BaseState>>,
    Query(q): Query<PathQ>,
) -> ApiResult<Json<Value>> {
    run(&st.app, move |app| {
        let n = app.read_note(&q.path)?;
        let html = app.render(&n.path, &n.content)?;
        Ok(Json(json!({ "note": n, "html": html })))
    })
    .await
}

#[derive(Deserialize)]
struct CommentsQ {
    path: String,
    #[serde(default)]
    resolved: bool,
}

async fn comments(
    State(st): State<Arc<BaseState>>,
    Query(q): Query<CommentsQ>,
) -> ApiResult<Json<Value>> {
    run(&st.app, move |app| {
        Ok(Json(
            json!({ "comments": app.list_comments(&q.path, q.resolved)? }),
        ))
    })
    .await
}

#[derive(Deserialize)]
struct AddCommentReq {
    path: String,
    parent: Option<i64>,
    #[serde(default)]
    quote: String,
    body: String,
}

async fn add_comment(
    State(st): State<Arc<BaseState>>,
    Json(r): Json<AddCommentReq>,
) -> ApiResult<Json<Value>> {
    run(&st.app, move |app| {
        let c = app.add_comment(&r.path, r.parent, &r.quote, "", "", &r.body, "docscrab")?;
        Ok(Json(json!({ "comment": c })))
    })
    .await
}

#[derive(Deserialize)]
struct BodyReq {
    body: String,
}

async fn edit_comment(
    State(st): State<Arc<BaseState>>,
    Path(id): Path<i64>,
    Json(r): Json<BodyReq>,
) -> ApiResult<Json<Value>> {
    run(&st.app, move |app| {
        app.edit_comment(id, &r.body, "docscrab")?;
        Ok(ok())
    })
    .await
}

async fn delete_comment(
    State(st): State<Arc<BaseState>>,
    Path(id): Path<i64>,
) -> ApiResult<Json<Value>> {
    run(&st.app, move |app| {
        app.delete_comment(id, "docscrab")?;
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

async fn resolve_comment(
    State(st): State<Arc<BaseState>>,
    Path(id): Path<i64>,
    Json(r): Json<ResolveReq>,
) -> ApiResult<Json<Value>> {
    run(&st.app, move |app| {
        app.resolve_comment(id, r.resolved, "docscrab")?;
        Ok(ok())
    })
    .await
}

#[derive(Deserialize)]
struct ReactReq {
    emoji: String,
}

async fn react(
    State(st): State<Arc<BaseState>>,
    Path(id): Path<i64>,
    Json(r): Json<ReactReq>,
) -> ApiResult<Json<Value>> {
    run(&st.app, move |app| {
        Ok(Json(json!({ "on": app.react(id, &r.emoji, "docscrab")? })))
    })
    .await
}

#[derive(Deserialize)]
struct SugQ {
    path: Option<String>,
    #[serde(default)]
    pending: bool,
}

async fn suggestions(
    State(st): State<Arc<BaseState>>,
    Query(q): Query<SugQ>,
) -> ApiResult<Json<Value>> {
    run(&st.app, move |app| {
        Ok(Json(json!({
            "suggestions": app.list_suggestions(q.path.as_deref(), q.pending)?
        })))
    })
    .await
}

#[derive(Deserialize)]
struct AddSugReq {
    path: String,
    old: String,
    new: String,
    #[serde(default)]
    reason: String,
}

async fn add_suggestion(
    State(st): State<Arc<BaseState>>,
    Json(r): Json<AddSugReq>,
) -> ApiResult<Json<Value>> {
    run(&st.app, move |app| {
        let s = app.suggest(&r.path, &r.old, &r.new, &r.reason, "docscrab")?;
        Ok(Json(json!({ "suggestion": s })))
    })
    .await
}

async fn accept_suggestion(
    State(st): State<Arc<BaseState>>,
    Path(id): Path<i64>,
) -> ApiResult<Json<Value>> {
    run(&st.app, move |app| {
        Ok(Json(
            json!({ "suggestion": app.decide_suggestion(id, true, "docscrab")? }),
        ))
    })
    .await
}

async fn reject_suggestion(
    State(st): State<Arc<BaseState>>,
    Path(id): Path<i64>,
) -> ApiResult<Json<Value>> {
    run(&st.app, move |app| {
        Ok(Json(
            json!({ "suggestion": app.decide_suggestion(id, false, "docscrab")? }),
        ))
    })
    .await
}

async fn get_tables(
    State(st): State<Arc<BaseState>>,
    Query(q): Query<PathQ>,
) -> ApiResult<Json<Value>> {
    run(&st.app, move |app| {
        let (path, hash, tables) = app.tables(&q.path)?;
        Ok(Json(json!({
            "path": path,
            "hash": hash,
            "tables": tables.iter().map(|t| t.to_json()).collect::<Vec<_>>(),
        })))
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

async fn update_table(
    State(st): State<Arc<BaseState>>,
    Json(r): Json<TableReq>,
) -> ApiResult<Json<Value>> {
    run(&st.app, move |app| {
        let (w, t) = app.update_table(
            &r.path,
            r.table.as_deref(),
            &r.ops,
            r.expected_hash.as_deref(),
            "docscrab",
        )?;
        Ok(Json(
            json!({ "path": w.path, "hash": w.hash, "table": t.to_json() }),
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

async fn edit_section(
    State(st): State<Arc<BaseState>>,
    Json(r): Json<SectionReq>,
) -> ApiResult<Json<Value>> {
    run(&st.app, move |app| {
        let w = app.edit_section(
            &r.path,
            &r.heading,
            &r.action,
            &r.text,
            r.expected_hash.as_deref(),
            "docscrab",
        )?;
        Ok(Json(serde_json::to_value(w).unwrap()))
    })
    .await
}

async fn outline(
    State(st): State<Arc<BaseState>>,
    Query(q): Query<PathQ>,
) -> ApiResult<Json<Value>> {
    run(&st.app, move |app| {
        let n = app.read_note(&q.path)?;
        let o: Vec<Value> = docs::outline(&n.content)
            .into_iter()
            .map(|(line, level, text)| json!({ "line": line, "level": level, "text": text }))
            .collect();
        Ok(Json(json!({ "outline": o })))
    })
    .await
}

async fn doc_meta(
    State(st): State<Arc<BaseState>>,
    Query(q): Query<PathQ>,
) -> ApiResult<Json<Value>> {
    run(&st.app, move |app| Ok(Json(app.doc_meta(&q.path)?))).await
}

#[derive(Deserialize)]
struct ArtifactReq {
    path: String,
    html: String,
}

async fn write_artifact(
    State(st): State<Arc<BaseState>>,
    Json(r): Json<ArtifactReq>,
) -> ApiResult<Json<Value>> {
    run(&st.app, move |app| {
        let p = app.write_artifact(&r.path, &r.html, "docscrab")?;
        Ok(Json(json!({ "path": p })))
    })
    .await
}

async fn artifact(
    State(st): State<Arc<BaseState>>,
    Path(path): Path<String>,
) -> ApiResult<Response> {
    let p = path.clone();
    let bytes = run(&st.app, move |app| app.read_file(&p)).await?;
    let mut r = Response::new(axum::body::Body::from(bytes));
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
        header::REFERRER_POLICY,
        HeaderValue::from_static("no-referrer"),
    );
    h.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    Ok(r)
}

#[derive(Deserialize)]
struct SharesQ {
    path: Option<String>,
}

async fn shares(
    State(st): State<Arc<BaseState>>,
    Query(q): Query<SharesQ>,
) -> ApiResult<Json<Value>> {
    run(&st.app, move |app| {
        Ok(Json(json!({ "shares": app.shares(q.path.as_deref())? })))
    })
    .await
}

#[derive(Deserialize)]
struct CreateShareReq {
    path: String,
    days: Option<i64>,
}

async fn create_share(
    State(st): State<Arc<BaseState>>,
    Json(r): Json<CreateShareReq>,
) -> ApiResult<Json<Value>> {
    run(&st.app, move |app| {
        Ok(Json(json!({ "share": app.create_share(&r.path, r.days)? })))
    })
    .await
}

async fn delete_share(
    State(st): State<Arc<BaseState>>,
    Path(token): Path<String>,
) -> ApiResult<Json<Value>> {
    run(&st.app, move |app| {
        app.delete_share(&token)?;
        Ok(ok())
    })
    .await
}

async fn share_page(State(st): State<Arc<BaseState>>, Path(token): Path<String>) -> Response {
    let res = run(&st.app, move |app| {
        let (_path, title, html) = app.shared_note(&token)?;
        Ok(crate::export::share_page(&title, &html, &token))
    })
    .await;
    match res {
        Ok(page) => {
            let mut r = Response::new(axum::body::Body::from(page));
            let h = r.headers_mut();
            h.insert(
                header::CONTENT_TYPE,
                HeaderValue::from_static("text/html; charset=utf-8"),
            );
            h.insert(
                header::REFERRER_POLICY,
                HeaderValue::from_static("no-referrer"),
            );
            h.insert(
                header::CONTENT_SECURITY_POLICY,
                HeaderValue::from_static(
                    "default-src 'self'; img-src 'self' data: blob: https:; style-src 'self' 'unsafe-inline'; script-src 'none'; frame-ancestors 'none'",
                ),
            );
            r
        }
        Err(ApiError(code, msg)) => (code, msg).into_response(),
    }
}

async fn share_file(
    State(st): State<Arc<BaseState>>,
    Path((token, path)): Path<(String, String)>,
) -> ApiResult<Response> {
    let p_mime = path.clone();
    let bytes = run(&st.app, move |app| {
        let note_path = app
            .idx()
            .open_share(&token)?
            .ok_or_else(|| AppError::NotFound("share link not found or expired".into()))?;
        let target = app
            .idx()
            .resolver()?
            .resolve(&note_path, &path)
            .unwrap_or(path);
        app.read_file(&target)
    })
    .await?;
    let mime = mime_guess::from_path(&p_mime).first_or_octet_stream();
    Ok((
        StatusCode::OK,
        [(header::CONTENT_TYPE, mime.as_ref().to_string())],
        bytes,
    )
        .into_response())
}

#[derive(Deserialize)]
struct ExportQ {
    path: String,
    #[serde(default = "md_fmt")]
    format: String,
}

fn md_fmt() -> String {
    "md".into()
}

async fn export(State(st): State<Arc<BaseState>>, Query(q): Query<ExportQ>) -> ApiResult<Response> {
    let (name, mime, bytes) = run(&st.app, move |app| {
        let n = app.read_note(&q.path)?;
        let stem = crab_core::note::stem(&n.path).to_string();
        match q.format.as_str() {
            "html" => {
                let html = app.render(&n.path, &n.content)?;
                Ok((
                    format!("{stem}.html"),
                    "text/html; charset=utf-8",
                    crate::export::standalone_html(app, &n.title, &html).into_bytes(),
                ))
            }
            "docx" => Ok((
                format!("{stem}.docx"),
                "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
                crate::export::docx(app, &n.path, &n.content).map_err(AppError::Other)?,
            )),
            "md" => Ok((
                format!("{stem}.md"),
                "text/markdown; charset=utf-8",
                n.content.into_bytes(),
            )),
            other => Err(AppError::BadRequest(format!(
                "unknown export format: {other}"
            ))),
        }
    })
    .await?;
    let mut r = Response::new(axum::body::Body::from(bytes));
    let h = r.headers_mut();
    h.insert(header::CONTENT_TYPE, HeaderValue::from_static(mime));
    if let Ok(v) = HeaderValue::from_str(&format!(
        "attachment; filename=\"{}\"",
        crab_core::render::url_encode(&name)
    )) {
        h.insert(header::CONTENT_DISPOSITION, v);
    }
    Ok(r)
}

#[derive(Deserialize)]
struct BaseReq {
    spec: String,
}

async fn base_query(
    State(st): State<Arc<BaseState>>,
    Json(r): Json<BaseReq>,
) -> ApiResult<Json<Value>> {
    run(&st.app, move |app| {
        let spec = bases::parse_spec(&r.spec).map_err(AppError::BadRequest)?;
        Ok(Json(
            serde_json::to_value(run_base_query(app, &spec)?).unwrap(),
        ))
    })
    .await
}
