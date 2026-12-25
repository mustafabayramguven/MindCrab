mod store;

use anyhow::Result;
use axum::extract::{Query, State};
use axum::routing::{get, post};
use axum::{Json, Router};
use clap::builder::BoolishValueParser;
use clap::{Parser, Subcommand};
use crab_core::{App, Settings, watch};
use crab_http::{
    ApiResult, AppLinks, BaseState, HttpConfig, assets, finish_router, mount_api, run, serve,
};
use rust_embed::RustEmbed;
use serde::Deserialize;
use serde_json::{Value, json};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;
use store::{DayHook, NewTask, TaskFilter};

#[derive(RustEmbed)]
#[folder = "web/"]
struct Assets;

#[derive(Parser)]
#[command(
    name = "daycrab",
    version,
    about = "Calendar, tasks and journal for MindCrab vaults"
)]
struct Cli {
    #[arg(long, env = "CRAB_VAULT", default_value = "./vault", global = true)]
    vault: PathBuf,
    #[arg(long, env = "CRAB_DATA", global = true)]
    data: Option<PathBuf>,
    #[arg(long, env = "DAYCRAB_HOST", default_value = "0.0.0.0", global = true)]
    host: String,
    #[arg(long, env = "DAYCRAB_PORT", default_value_t = 3438, global = true)]
    port: u16,
    #[arg(long, env = "CRAB_TOKEN", hide_env_values = true, global = true)]
    token: Option<String>,
    #[arg(long, env = "CRAB_COOKIE_SECURE", global = true, value_parser = BoolishValueParser::new())]
    cookie_secure: bool,
    #[arg(
        long,
        env = "MINDCRAB_DAILY_DIR",
        default_value = "Journal",
        global = true
    )]
    daily_dir: String,
    #[arg(
        long,
        env = "MINDCRAB_TEMPLATES_DIR",
        default_value = "Templates",
        global = true
    )]
    templates_dir: String,
    #[command(subcommand)]
    cmd: Option<Cmd>,
}

#[derive(Subcommand)]
enum Cmd {
    Serve,
    Reindex,
    Token,
}

#[derive(Deserialize)]
struct TasksQ {
    #[serde(default, deserialize_with = "crab_http::flag")]
    done: bool,
    due_before: Option<String>,
    q: Option<String>,
    path: Option<String>,
    from: Option<String>,
    to: Option<String>,
}

async fn api_tasks(
    State(st): State<Arc<BaseState>>,
    Query(q): Query<TasksQ>,
) -> ApiResult<Json<Value>> {
    run(&st.app, move |app| {
        let f = TaskFilter {
            include_done: q.done,
            due_before: q.due_before,
            query: q.q,
            path: q.path,
            from: q.from,
            to: q.to,
        };
        Ok(Json(json!({ "tasks": store::list_tasks(app, &f)? })))
    })
    .await
}

#[derive(Deserialize)]
struct AddTaskReq {
    text: String,
    due: Option<String>,
    start: Option<String>,
    end: Option<String>,
    #[serde(default)]
    priority: i32,
    path: Option<String>,
    parent: Option<TaskRef>,
}

#[derive(Deserialize)]
struct TaskRef {
    path: String,
    line: usize,
    raw: String,
    /// The client's own day (`YYYY-MM-DD`) for a `✅` stamp; the server's day if absent.
    #[serde(default)]
    today: Option<String>,
}

async fn api_add_task(
    State(st): State<Arc<BaseState>>,
    Json(r): Json<AddTaskReq>,
) -> ApiResult<Json<Value>> {
    run(&st.app, move |app| {
        let n = NewTask {
            text: r.text,
            due: r.due,
            start: r.start,
            end: r.end,
            priority: r.priority,
            path: r.path,
            parent: r.parent.map(|p| (p.path, p.line, p.raw)),
        };
        Ok(Json(
            serde_json::to_value(store::create_task(app, &n, "daycrab")?).unwrap(),
        ))
    })
    .await
}

async fn api_toggle_task(
    State(st): State<Arc<BaseState>>,
    Json(r): Json<TaskRef>,
) -> ApiResult<Json<Value>> {
    run(&st.app, move |app| {
        Ok(Json(
            serde_json::to_value(store::toggle_task(
                app,
                &r.path,
                r.line,
                &r.raw,
                r.today.as_deref(),
                "daycrab",
            )?)
            .unwrap(),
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
    due: Option<String>,
    start: Option<String>,
    end: Option<String>,
    priority: Option<i32>,
    done: Option<bool>,
    /// The client's own day (`YYYY-MM-DD`) for a `✅` stamp; the server's day if absent.
    today: Option<String>,
}

async fn api_edit_task(
    State(st): State<Arc<BaseState>>,
    Json(r): Json<EditTaskReq>,
) -> ApiResult<Json<Value>> {
    run(&st.app, move |app| {
        let e = crab_tasks::Edit {
            text: r.text,
            due: r.due,
            start: r.start,
            end: r.end,
            priority: r.priority,
            done: r.done,
        };
        Ok(Json(
            serde_json::to_value(store::edit_task(
                app,
                &r.path,
                r.line,
                &r.raw,
                &e,
                r.today.as_deref(),
                "daycrab",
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

async fn api_delete_task(
    State(st): State<Arc<BaseState>>,
    Json(r): Json<DeleteTaskReq>,
) -> ApiResult<Json<Value>> {
    run(&st.app, move |app| {
        Ok(Json(
            serde_json::to_value(store::delete_task(
                app, &r.path, r.line, &r.raw, r.subtree, "daycrab",
            )?)
            .unwrap(),
        ))
    })
    .await
}

#[derive(Deserialize)]
struct DailyReq {
    date: Option<String>,
    #[serde(default)]
    period: String,
}

async fn api_daily(
    State(st): State<Arc<BaseState>>,
    Json(r): Json<DailyReq>,
) -> ApiResult<Json<Value>> {
    run(&st.app, move |app| {
        let p = if r.period.is_empty() {
            "day"
        } else {
            r.period.as_str()
        };
        let path = app.ensure_period(p, r.date.as_deref(), "daycrab")?;
        Ok(Json(json!({ "path": path })))
    })
    .await
}

#[derive(Deserialize)]
struct PathQ {
    path: String,
}

async fn api_get_note(
    State(st): State<Arc<BaseState>>,
    Query(q): Query<PathQ>,
) -> ApiResult<Json<Value>> {
    run(&st.app, move |app| {
        Ok(Json(serde_json::to_value(app.read_note(&q.path)?).unwrap()))
    })
    .await
}

#[derive(Deserialize)]
struct PutNoteReq {
    path: String,
    content: String,
    expected_hash: Option<String>,
}

async fn api_put_note(
    State(st): State<Arc<BaseState>>,
    Json(r): Json<PutNoteReq>,
) -> ApiResult<Json<Value>> {
    run(&st.app, move |app| {
        Ok(Json(
            serde_json::to_value(app.write_note(
                &r.path,
                &r.content,
                r.expected_hash.as_deref(),
                "daycrab",
            )?)
            .unwrap(),
        ))
    })
    .await
}

async fn api_tree(State(st): State<Arc<BaseState>>) -> ApiResult<Json<Value>> {
    run(&st.app, |app| {
        Ok(Json(
            json!({ "notes": app.idx().list(None, false, 100_000)? }),
        ))
    })
    .await
}

fn router(base: Arc<BaseState>) -> Router {
    let protected = Router::new()
        .route("/tasks", get(api_tasks).post(api_add_task))
        .route("/tasks/toggle", post(api_toggle_task))
        .route("/tasks/edit", post(api_edit_task))
        .route("/tasks/delete", post(api_delete_task))
        .route("/daily", post(api_daily))
        .route("/note", get(api_get_note).put(api_put_note))
        .route("/tree", get(api_tree))
        .with_state(base.clone());

    let api = mount_api(base, protected, &["/tasks", "/tree"]);
    finish_router(
        Router::new()
            .nest("/api", api)
            .merge(assets::routes::<Assets>()),
        crab_core::vault::MAX_NOTE_BYTES + 1024 * 1024,
    )
}

fn main() -> Result<()> {
    let cli = Cli::parse();
    tracing_subscriber::fmt()
        .with_writer(std::io::stderr)
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "daycrab=info,tower_http=warn".into()),
        )
        .init();

    let vault = std::env::var_os("MINDCRAB_VAULT")
        .filter(|_| std::env::var_os("CRAB_VAULT").is_none())
        .map(PathBuf::from)
        .unwrap_or(cli.vault);
    let data = cli
        .data
        .or_else(|| std::env::var_os("MINDCRAB_DATA").map(PathBuf::from));
    let env_tok = cli.token.or_else(|| std::env::var("MINDCRAB_TOKEN").ok());
    let settings = Settings {
        daily_dir: cli.daily_dir.trim_matches('/').to_string(),
        templates_dir: cli.templates_dir.trim_matches('/').to_string(),
        ..Default::default()
    };
    let app = Arc::new(App::open_with_db(
        &vault,
        data,
        "daycrab.db",
        settings,
        Some(Arc::new(DayHook)),
    )?);
    if matches!(cli.cmd, Some(Cmd::Reindex)) {
        let (c, r) = app.sync(true)?;
        eprintln!("reindexed {c} notes, removed {r}");
        return Ok(());
    }
    let (web_token, is_new) = crab_core::ensure_token(&app.data_dir, env_tok, "MINDCRAB_TOKEN")?;
    if matches!(cli.cmd, Some(Cmd::Token)) {
        println!("{web_token}");
        return Ok(());
    }
    app.full_sync()?;
    if is_new {
        tracing::warn!(
            "generated a login token: read it from {}/mindcrab_token",
            app.data_dir.display()
        );
    }
    watch::spawn(app.clone());
    watch::spawn_periodic(app.clone(), Duration::from_secs(300));
    let base = BaseState::new(
        app,
        HttpConfig {
            app_name: "daycrab",
            web_token,
            cookie_secure: cli.cookie_secure,
            links: AppLinks::from_env(),
        },
    );
    serve(router(base), &cli.host, cli.port, "DayCrab")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tasks_crud_and_daily_note() {
        let d = tempfile::tempdir().unwrap();
        let a = App::open_with_db(
            d.path(),
            None,
            "daycrab.db",
            Settings::default(),
            Some(Arc::new(DayHook)),
        )
        .unwrap();
        let n = NewTask {
            text: "Alışveriş yap".into(),
            due: Some("2026-12-20".into()),
            start: Some("10:00".into()),
            end: Some("11:00".into()),
            priority: 2,
            ..Default::default()
        };
        store::create_task(&a, &n, "test").unwrap();
        let rows = store::list_tasks(&a, &TaskFilter::default()).unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].path, "Journal/2026-12-20.md");
        assert_eq!(rows[0].time.as_deref(), Some("10:00"));
        store::toggle_task(
            &a,
            &rows[0].path,
            rows[0].line as usize,
            &rows[0].raw,
            // The phone's day, e.g. a tap at 00:30 Istanbul time.
            Some("2026-12-21"),
            "test",
        )
        .unwrap();
        assert!(
            a.vault
                .read("Journal/2026-12-20.md")
                .unwrap()
                .contains("✅ 2026-12-21")
        );
        assert!(
            store::list_tasks(&a, &TaskFilter::default())
                .unwrap()
                .is_empty()
        );
        assert_eq!(
            store::list_tasks(
                &a,
                &TaskFilter {
                    include_done: true,
                    ..Default::default()
                }
            )
            .unwrap()
            .len(),
            1
        );
    }
}
