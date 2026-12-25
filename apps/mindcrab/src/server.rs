//! HTTP server: web UI, REST API (`/api/*`) and MCP over Streamable HTTP (`/mcp`).

use crate::app::{AResult, App, AppError};
#[allow(unused_imports)]
use crate::app::{CollabExt, DocsExt, MemoryStoreExt, StoreExt};
use crate::scope::Profile;
use axum::body::Bytes;
use axum::extract::{DefaultBodyLimit, Path, Query, State};
use axum::http::{HeaderMap, header};
use axum::middleware;
use axum::routing::{get, post};
use axum::{Json, Router};
use crab_http::{ApiResult, auth, etag};
use serde::Deserialize;
use serde_json::{Value, json};
use std::sync::Arc;

use docscrab::api as docs_api;

pub struct Config {
    pub web_token: String,
    pub mcp_token: String,
    pub mcp_read_only: bool,
    /// Memory profile of the main MCP token.
    pub mcp_profile: Profile,
    pub cookie_secure: bool,
}

pub struct Shared {
    pub app: Arc<App>,
    /// MCP over HTTP, served by IntCrab's handlers on the same app.
    mcp: Arc<intcrab::server::Shared>,
}

type St = State<Arc<Shared>>;

impl crab_http::Host for Shared {
    fn core(&self) -> &Arc<crab_core::App> {
        &self.app.core
    }
}

/// Runs blocking work (SQLite, filesystem) off the async runtime.
async fn run<T, F>(st: &Arc<Shared>, f: F) -> ApiResult<T>
where
    T: Send + 'static,
    F: FnOnce(&App) -> AResult<T> + Send + 'static,
{
    let app = st.app.clone();
    crab_http::error::run_blocking(move || f(&app)).await
}

// ------------------------------------------------------------------ router

/// GET endpoints whose JSON depends only on the index and `.mcpignore`.
const GEN_ROUTES: &[&str] = &["/tree", "/tags", "/graph"];

pub fn router(shared: Arc<Shared>) -> Router {
    // Logins, sessions, throttling and ETags are crab-http's, as in the standalone apps.
    let base = shared.mcp.base.clone();
    let api = Router::new()
        .route("/session", get(session_info))
        .route("/append", post(append))
        .route("/tree", get(tree))
        .route(
            "/note",
            get(get_note)
                .put(put_note)
                .delete(delete_note)
                .post(create_note),
        )
        .route("/note/rename", post(rename_note))
        .route("/folder/rename", post(rename_folder))
        .route("/related", get(related))
        .route("/embed-status", get(embed_status))
        .route("/templates", get(templates))
        .route("/template/render", post(render_template))
        .route("/folder", post(create_folder).delete(delete_folder))
        .route("/search", get(search))
        .route("/links", get(links))
        .route("/tags", get(tags))
        .route("/graph", get(graph))
        .route("/history", get(history))
        .route("/revision", get(revision))
        .route("/restore", post(restore))
        .route("/render", post(render))
        .route("/daily", post(daily))
        .route("/resolve", get(resolve))
        .route("/upload", post(upload))
        .route("/file/{*path}", get(crab_http::files::file::<Shared>))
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
        .route("/tasks", get(tasks).post(add_task))
        .route("/tasks/toggle", post(toggle_task))
        .route("/tasks/edit", post(edit_task))
        .route("/tasks/delete", post(delete_task))
        .route("/base", post(base_query))
        .route("/memory-review", get(memory_review))
        .route("/remove-line", post(remove_line))
        .route("/memory/{id}/archive", post(memory_archive))
        .route("/memory/{id}/confirm", post(memory_confirm))
        .route("/preview", get(preview))
        .route(
            "/canvas",
            get(get_canvas)
                .put(put_canvas)
                .layer(DefaultBodyLimit::max(crate::vault::MAX_NOTE_BYTES)),
        )
        .merge(docs_api::routes::<Shared>())
        .merge(docs_api::event_routes::<Shared>())
        .layer(middleware::from_fn_with_state(
            (base.clone(), GEN_ROUTES),
            etag::etag_middleware,
        ))
        .layer(middleware::from_fn_with_state(
            base.clone(),
            auth::require_auth,
        ))
        .merge(
            Router::new()
                .route("/login", post(auth::login))
                .route("/logout", post(auth::logout))
                .with_state(base),
        )
        .route("/health", get(|| async { "ok" }));

    let mcp = intcrab::server::mcp_routes(shared.mcp.clone());
    let router = Router::new()
        .nest("/api", api)
        .merge(docs_api::public_routes::<Shared>())
        .merge(crate::web::routes())
        .with_state(shared)
        .merge(mcp);
    crab_http::finish_router(router, crate::vault::MAX_FILE_BYTES + 1024 * 1024)
}

pub fn shared(app: Arc<App>, cfg: Config) -> Arc<Shared> {
    let mcp = intcrab::server::shared(
        app.clone(),
        intcrab::server::Config {
            mcp_token: cfg.mcp_token,
            mcp_read_only: cfg.mcp_read_only,
            mcp_profile: cfg.mcp_profile,
        },
        cfg.web_token,
        cfg.cookie_secure,
    );
    Arc::new(Shared { app, mcp })
}

// ------------------------------------------------------------------ notes

#[derive(Deserialize)]
struct PathQ {
    path: String,
}

async fn tree(State(st): St) -> ApiResult<Json<Value>> {
    run(&st, |app| {
        let idx = app.idx();
        let notes = idx.list(None, false, 1_000_000)?;
        let folders = idx.folders()?;
        let pending = idx.pending_count()?;
        let files = idx.all_file_paths()?;
        let suggestions = idx.pending_suggestion_count()?;
        drop(idx);
        Ok(Json(json!({
            "notes": notes,
            "folders": folders,
            "files": files,
            "canvases": canvascrab::list_canvases(app)?,
            "hidden": app.ai_hidden_paths()?,
            "pending": pending,
            "suggestions": suggestions,
        })))
    })
    .await
}

async fn get_note(State(st): St, Query(q): Query<PathQ>) -> ApiResult<Json<Value>> {
    run(&st, move |app| {
        Ok(Json(serde_json::to_value(app.read_note(&q.path)?).unwrap()))
    })
    .await
}

#[derive(Deserialize)]
struct PutNote {
    path: String,
    content: String,
    expected_hash: Option<String>,
}

async fn put_note(State(st): St, Json(r): Json<PutNote>) -> ApiResult<Json<Value>> {
    run(&st, move |app| {
        let w = app.write_note(&r.path, &r.content, r.expected_hash.as_deref(), "web")?;
        Ok(Json(serde_json::to_value(w).unwrap()))
    })
    .await
}

#[derive(Deserialize)]
struct CreateNote {
    path: String,
    #[serde(default)]
    content: Option<String>,
    #[serde(default)]
    template: Option<String>,
}

async fn create_note(State(st): St, Json(r): Json<CreateNote>) -> ApiResult<Json<Value>> {
    run(&st, move |app| {
        let path = crate::vault::Vault::clean_note(&r.path)
            .map_err(|e| AppError::BadRequest(e.to_string()))?;
        let title = crate::note::stem(&path).to_string();
        let content = match (r.content, r.template.as_deref().filter(|t| !t.is_empty())) {
            (Some(c), _) => c,
            (None, Some(t)) => app.render_template_note(t, &title)?,
            (None, None) => format!("# {title}\n\n"),
        };
        let w = app.create_note(&path, &content, "web")?;
        Ok(Json(serde_json::to_value(w).unwrap()))
    })
    .await
}

async fn delete_note(State(st): St, Query(q): Query<PathQ>) -> ApiResult<Json<Value>> {
    run(&st, move |app| {
        app.delete_note(&q.path, "web")?;
        Ok(Json(json!({"ok": true})))
    })
    .await
}

#[derive(Deserialize)]
struct RenameReq {
    from: String,
    to: String,
}

async fn rename_note(State(st): St, Json(r): Json<RenameReq>) -> ApiResult<Json<Value>> {
    run(&st, move |app| {
        let (to, updated) = app.rename_note(&r.from, &r.to, "web")?;
        Ok(Json(json!({"path": to, "updated_links": updated})))
    })
    .await
}

async fn create_folder(State(st): St, Json(r): Json<PathQ>) -> ApiResult<Json<Value>> {
    run(&st, move |app| {
        Ok(Json(json!({"path": app.create_folder(&r.path)?})))
    })
    .await
}

async fn delete_folder(State(st): St, Query(q): Query<PathQ>) -> ApiResult<Json<Value>> {
    run(&st, move |app| {
        app.delete_folder(&q.path)?;
        Ok(Json(json!({"ok": true})))
    })
    .await
}

#[derive(Deserialize)]
struct SearchQ {
    q: String,
    limit: Option<usize>,
    mode: Option<String>,
}

async fn search(State(st): St, Query(q): Query<SearchQ>) -> ApiResult<Json<Value>> {
    run(&st, move |app| {
        let out = app.search(
            &q.q,
            q.limit.unwrap_or(30).min(200),
            q.mode.as_deref().unwrap_or("auto"),
        )?;
        Ok(Json(serde_json::to_value(out).unwrap()))
    })
    .await
}

async fn related(State(st): St, Query(q): Query<PathQ>) -> ApiResult<Json<Value>> {
    run(&st, move |app| {
        Ok(Json(json!({"related": app.related(&q.path, 10)?})))
    })
    .await
}

async fn embed_status(State(st): St) -> ApiResult<Json<Value>> {
    run(&st, |app| Ok(Json(app.embed_status()))).await
}

async fn templates(State(st): St) -> ApiResult<Json<Value>> {
    run(&st, |app| {
        Ok(Json(
            json!({"templates": app.templates()?, "folder": app.settings.templates_dir}),
        ))
    })
    .await
}

#[derive(Deserialize)]
struct TemplateReq {
    template: String,
    title: String,
}

async fn render_template(State(st): St, Json(r): Json<TemplateReq>) -> ApiResult<Json<Value>> {
    run(&st, move |app| {
        Ok(Json(
            json!({"content": app.render_template_note(&r.template, &r.title)?}),
        ))
    })
    .await
}

async fn rename_folder(State(st): St, Json(r): Json<RenameReq>) -> ApiResult<Json<Value>> {
    run(&st, move |app| {
        let (to, moved, updated) = app.rename_folder(&r.from, &r.to, "web")?;
        Ok(Json(
            json!({"path": to, "moved": moved, "updated_links": updated}),
        ))
    })
    .await
}

async fn links(State(st): St, Query(q): Query<PathQ>) -> ApiResult<Json<Value>> {
    run(&st, move |app| {
        let idx = app.idx();
        Ok(Json(json!({
            "backlinks": idx.backlinks(&q.path)?,
            "outgoing": idx.outgoing(&q.path)?,
            "unlinked": idx.unlinked_mentions(&q.path, 20)?,
        })))
    })
    .await
}

async fn tags(State(st): St) -> ApiResult<Json<Value>> {
    run(&st, |app| {
        let t: Vec<Value> = app
            .idx()
            .tag_counts()?
            .into_iter()
            .map(|(t, c)| json!({"tag": t, "count": c}))
            .collect();
        Ok(Json(json!({"tags": t})))
    })
    .await
}

async fn graph(State(st): St) -> ApiResult<Json<Value>> {
    run(&st, |app| {
        Ok(Json(serde_json::to_value(app.idx().graph()?).unwrap()))
    })
    .await
}

async fn history(State(st): St, Query(q): Query<PathQ>) -> ApiResult<Json<Value>> {
    run(&st, move |app| {
        Ok(Json(json!({"revisions": app.idx().revisions(&q.path)?})))
    })
    .await
}

#[derive(Deserialize)]
struct IdQ {
    id: i64,
}

async fn revision(State(st): St, Query(q): Query<IdQ>) -> ApiResult<Json<Value>> {
    run(&st, move |app| {
        let (path, content) = app
            .idx()
            .revision(q.id)?
            .ok_or_else(|| AppError::NotFound("revision not found".into()))?;
        Ok(Json(json!({"id": q.id, "path": path, "content": content})))
    })
    .await
}

async fn restore(State(st): St, Json(r): Json<IdQ>) -> ApiResult<Json<Value>> {
    run(&st, move |app| {
        Ok(Json(
            serde_json::to_value(app.restore_revision(r.id, "web")?).unwrap(),
        ))
    })
    .await
}

#[derive(Deserialize)]
struct RenderReq {
    path: String,
    content: String,
}

async fn render(State(st): St, Json(r): Json<RenderReq>) -> ApiResult<Json<Value>> {
    run(&st, move |app| {
        let (fm, _) = crate::note::split_frontmatter(&r.content);
        let fm = fm.map(crate::note::parse_frontmatter).unwrap_or_default();
        Ok(Json(
            json!({"html": app.render(&r.path, &r.content)?, "frontmatter": fm}),
        ))
    })
    .await
}

#[derive(Deserialize)]
struct DailyReq {
    date: Option<String>,
    period: Option<String>,
}

async fn daily(State(st): St, Json(r): Json<DailyReq>) -> ApiResult<Json<Value>> {
    run(&st, move |app| {
        Ok(Json(
            json!({"path": app.ensure_period(r.period.as_deref().unwrap_or("day"), r.date.as_deref(), "web")?}),
        ))
    })
    .await
}

#[derive(Deserialize)]
struct ResolveQ {
    from: String,
    target: String,
}

async fn resolve(State(st): St, Query(q): Query<ResolveQ>) -> ApiResult<Json<Value>> {
    run(&st, move |app| {
        Ok(Json(
            json!({"path": app.idx().resolve_link(&q.from, &q.target)?}),
        ))
    })
    .await
}

#[derive(Deserialize)]
struct UploadQ {
    name: String,
}

async fn upload(State(st): St, Query(q): Query<UploadQ>, body: Bytes) -> ApiResult<Json<Value>> {
    run(&st, move |app| {
        Ok(Json(json!({"path": app.upload(&q.name, &body)?})))
    })
    .await
}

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
        "url_with_token": format!("{base}/mcp/{}", st.mcp.cfg.mcp_token),
        "token": st.mcp.cfg.mcp_token,
        "read_only": st.mcp.cfg.mcp_read_only,
        "separate_token": st.mcp.cfg.mcp_token != st.mcp.base.cfg.web_token,
    }))
}

// ------------------------------------------------------------------ privacy & connections

async fn get_ai_ignore(State(st): St) -> ApiResult<Json<Value>> {
    run(&st, |app| {
        Ok(Json(
            json!({"text": app.ai_ignore_text()?, "hidden": app.ai_hidden_paths()?}),
        ))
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
        Ok(Json(json!({"hidden": app.ai_hidden_paths()?})))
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
    /// manual | review | smart | autonomous; without it the two switches decide.
    #[serde(default)]
    profile: Option<String>,
    #[serde(default)]
    folders: Vec<String>,
}

impl ConnReq {
    fn profile(&self) -> Result<Profile, AppError> {
        match self.profile.as_deref().filter(|p| !p.is_empty()) {
            Some(p) => Profile::parse(p)
                .ok_or_else(|| AppError::BadRequest(format!("unknown profile '{p}'"))),
            None => Ok(Profile::from_flags(self.review, self.auto_capture)),
        }
    }
}

async fn list_connections(State(st): St) -> ApiResult<Json<Value>> {
    run(&st, |app| {
        Ok(Json(json!({"connections": app.connections()?})))
    })
    .await
}

async fn create_connection(State(st): St, Json(r): Json<ConnReq>) -> ApiResult<Json<Value>> {
    run(&st, move |app| {
        let (id, token) =
            app.create_connection(&r.name, r.read_only, r.hidden, r.profile()?, &r.folders)?;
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
        app.update_connection(id, &r.name, r.read_only, r.hidden, r.profile()?, &r.folders)?;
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
    #[serde(default, deserialize_with = "crab_http::flag")]
    all: bool,
    before: Option<i64>,
    limit: Option<usize>,
}

async fn activity(State(st): St, Query(q): Query<ActivityQ>) -> ApiResult<Json<Value>> {
    run(&st, move |app| {
        Ok(Json(
            json!({"items": app.activity(!q.all, q.before, q.limit.unwrap_or(50))?}),
        ))
    })
    .await
}

async fn activity_diff(State(st): St, Path(id): Path<i64>) -> ApiResult<Json<Value>> {
    run(&st, move |app| Ok(Json(app.activity_diff(id)?))).await
}

async fn activity_undo(State(st): St, Path(id): Path<i64>) -> ApiResult<Json<Value>> {
    run(&st, move |app| {
        Ok(Json(json!({"path": app.undo_activity(id, "web")?})))
    })
    .await
}

async fn pending(State(st): St) -> ApiResult<Json<Value>> {
    run(&st, |app| Ok(Json(json!({"facts": app.pending_facts()?})))).await
}

#[derive(Deserialize, Default)]
struct ApproveReq {
    fact: Option<String>,
    topic: Option<String>,
    /// Replace the similar record the fact was queued against.
    #[serde(default)]
    replace: bool,
}

async fn pending_approve(
    State(st): St,
    Path(id): Path<i64>,
    body: Option<Json<ApproveReq>>,
) -> ApiResult<Json<Value>> {
    let r = body.map(|b| b.0).unwrap_or_default();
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
            serde_json::to_value(app.remove_line(&r.path, r.line, &r.raw, "web")?).unwrap(),
        ))
    })
    .await
}

async fn memory_archive(State(st): St, Path(id): Path<String>) -> ApiResult<Json<Value>> {
    run(&st, move |app| {
        app.archive_record(&id, None, None, Profile::Manual, "web")?;
        Ok(Json(json!({"ok": true})))
    })
    .await
}

async fn memory_confirm(State(st): St, Path(id): Path<String>) -> ApiResult<Json<Value>> {
    run(&st, move |app| {
        app.confirm_record(&id, "web")?;
        Ok(Json(json!({"ok": true})))
    })
    .await
}

// ------------------------------------------------------------------ tasks, bases, previews, canvases

#[derive(Deserialize)]
struct TasksQ {
    #[serde(default, deserialize_with = "crab_http::flag")]
    done: bool,
    /// Only count open tasks due on or before this day (`YYYY-MM-DD`) — for the nav badge.
    due_count: Option<String>,
    /// Only tasks whose day (due, else scheduled, else the daily note's date) is on or
    /// after this `YYYY-MM-DD` …
    from: Option<String>,
    /// … and on or before this one.
    to: Option<String>,
}

/// `YYYY-MM-DD` query parameter.
fn query_date(d: Option<String>, what: &str) -> Result<Option<String>, AppError> {
    match d.filter(|d| !d.is_empty()) {
        None => Ok(None),
        Some(d) if d.len() == 10 && chrono::NaiveDate::parse_from_str(&d, "%Y-%m-%d").is_ok() => {
            Ok(Some(d))
        }
        Some(_) => Err(AppError::BadRequest(format!("{what} must be YYYY-MM-DD"))),
    }
}

async fn tasks(State(st): St, Query(q): Query<TasksQ>) -> ApiResult<Json<Value>> {
    run(&st, move |app| {
        if let Some(day) = q.due_count {
            return Ok(Json(json!({"due": app.idx().count_due_tasks(&day)?})));
        }
        let f = crate::features::TaskFilter {
            include_done: q.done,
            from: query_date(q.from, "from")?,
            to: query_date(q.to, "to")?,
            ..Default::default()
        };
        Ok(Json(json!({"tasks": app.tasks(&f, None)?})))
    })
    .await
}

/// The task a write refers to: its note, 1-based line and the line as last read.
#[derive(Deserialize)]
struct TaskRef {
    path: String,
    line: usize,
    raw: String,
}

#[derive(Deserialize)]
struct AddTaskReq {
    text: String,
    due: Option<String>,
    /// Start time `HH:MM`.
    start: Option<String>,
    /// End time `HH:MM`.
    end: Option<String>,
    path: Option<String>,
    #[serde(default)]
    priority: i32,
    /// Add as a subtask of this task.
    parent: Option<TaskRef>,
}

async fn add_task(State(st): St, Json(r): Json<AddTaskReq>) -> ApiResult<Json<Value>> {
    run(&st, move |app| {
        let n = crate::features::NewTask {
            text: r.text,
            due: r.due,
            start: r.start,
            end: r.end,
            priority: r.priority,
            path: r.path,
            parent: r.parent.map(|p| (p.path, p.line, p.raw)),
        };
        Ok(Json(
            serde_json::to_value(app.create_task(&n, "web")?).unwrap(),
        ))
    })
    .await
}

#[derive(Deserialize)]
struct EditTaskReq {
    path: String,
    line: usize,
    raw: String,
    text: Option<String>,
    /// `""` removes the field.
    due: Option<String>,
    start: Option<String>,
    end: Option<String>,
    /// 3 🔺, 2 ⏫, 1 🔼, 0 none, -1 🔽, -2 ⏬.
    priority: Option<i32>,
    done: Option<bool>,
    /// The client's own day (`YYYY-MM-DD`) for a `✅` stamp; the server's day if absent.
    today: Option<String>,
}

async fn edit_task(State(st): St, Json(r): Json<EditTaskReq>) -> ApiResult<Json<Value>> {
    run(&st, move |app| {
        let e = crate::tasks::Edit {
            text: r.text,
            due: r.due,
            start: r.start,
            end: r.end,
            priority: r.priority,
            done: r.done,
        };
        Ok(Json(
            serde_json::to_value(app.edit_task_on(
                &r.path,
                r.line,
                &r.raw,
                &e,
                r.today.as_deref(),
                "web",
            )?)
            .unwrap(),
        ))
    })
    .await
}

#[derive(Deserialize)]
struct DeleteTaskReq {
    path: String,
    line: usize,
    raw: String,
    #[serde(default)]
    subtree: bool,
}

async fn delete_task(State(st): St, Json(r): Json<DeleteTaskReq>) -> ApiResult<Json<Value>> {
    run(&st, move |app| {
        Ok(Json(
            serde_json::to_value(app.delete_task(&r.path, r.line, &r.raw, r.subtree, "web")?)
                .unwrap(),
        ))
    })
    .await
}

#[derive(Deserialize)]
struct ToggleReq {
    path: String,
    line: usize,
    raw: String,
    /// The client's own day (`YYYY-MM-DD`) for the `✅` stamp; the server's day if absent.
    today: Option<String>,
}

async fn toggle_task(State(st): St, Json(r): Json<ToggleReq>) -> ApiResult<Json<Value>> {
    run(&st, move |app| {
        Ok(Json(
            serde_json::to_value(app.toggle_task_on(
                &r.path,
                r.line,
                &r.raw,
                r.today.as_deref(),
                "web",
            )?)
            .unwrap(),
        ))
    })
    .await
}

#[derive(Deserialize)]
struct BaseReq {
    spec: String,
}

async fn base_query(State(st): St, Json(r): Json<BaseReq>) -> ApiResult<Json<Value>> {
    run(&st, move |app| {
        let spec = crate::bases::parse_spec(&r.spec).map_err(AppError::BadRequest)?;
        Ok(Json(
            serde_json::to_value(app.base_query(&spec, None)?).unwrap(),
        ))
    })
    .await
}

#[derive(Deserialize)]
struct PreviewQ {
    path: String,
    anchor: Option<String>,
}

async fn preview(State(st): St, Query(q): Query<PreviewQ>) -> ApiResult<Json<Value>> {
    run(&st, move |app| {
        let path = app.find_note(&q.path)?;
        Ok(Json(json!({"path": path, "title": app.title_of(&path), "html": app.preview(&path, q.anchor.as_deref())?})))
    })
    .await
}

async fn get_canvas(State(st): St, Query(q): Query<PathQ>) -> ApiResult<Json<Value>> {
    run(&st, move |app| Ok(Json(canvascrab::board(app, &q.path)?))).await
}

#[derive(Deserialize)]
struct CanvasReq {
    path: String,
    content: Value,
    /// Hash of the version this replaces; `new` for a board that must not exist yet.
    expected_hash: Option<String>,
}

async fn put_canvas(State(st): St, Json(r): Json<CanvasReq>) -> ApiResult<Json<Value>> {
    run(&st, move |app| {
        let text = r.content.to_string();
        let expected = r.expected_hash.as_deref();
        let (path, hash) = canvascrab::write_canvas(app, &r.path, &text, expected, "web")?;
        Ok(Json(json!({"path": path, "hash": hash})))
    })
    .await
}

async fn session_info(State(st): St) -> Json<Value> {
    let s = &st.app.settings;
    Json(json!({
        "ok": true,
        "version": env!("CARGO_PKG_VERSION"),
        "settings": {
            "daily_dir": s.daily_dir,
            "memory_dir": s.memory_dir,
            "templates_dir": s.templates_dir,
            "attachments_dir": s.attachments_dir,
        }
    }))
}

#[derive(Deserialize)]
struct AppendReq {
    path: String,
    text: String,
    heading: Option<String>,
}

async fn append(State(st): St, Json(r): Json<AppendReq>) -> ApiResult<Json<Value>> {
    run(&st, move |app| {
        Ok(Json(
            serde_json::to_value(app.append(&r.path, &r.text, r.heading.as_deref(), "web")?)
                .unwrap(),
        ))
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn task_bodies_take_an_optional_day() {
        let old: ToggleReq =
            serde_json::from_str(r#"{"path":"a.md","line":3,"raw":"- [ ] x"}"#).unwrap();
        assert!(old.today.is_none());
        let new: ToggleReq = serde_json::from_str(
            r#"{"path":"a.md","line":3,"raw":"- [ ] x","today":"2026-12-21"}"#,
        )
        .unwrap();
        assert_eq!(new.today.as_deref(), Some("2026-12-21"));
        let e: EditTaskReq = serde_json::from_str(
            r#"{"path":"a.md","line":3,"raw":"- [ ] x","done":true,"today":"2026-12-21"}"#,
        )
        .unwrap();
        assert_eq!(e.today.as_deref(), Some("2026-12-21"));
    }
}
