mod seed;

use anyhow::Result;
use axum::body::Bytes;
use axum::extract::{DefaultBodyLimit, Path, Query, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use clap::builder::BoolishValueParser;
use clap::{Parser, Subcommand};
use crab_core::{App, AppError, Settings, Vault, watch};
use crab_http::{
    ApiResult, AppLinks, BaseState, HttpConfig, assets, finish_router, mount_api, run, serve,
};
use rust_embed::RustEmbed;
use serde::Deserialize;
use serde_json::{Value, json};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

#[derive(RustEmbed)]
#[folder = "web/"]
struct Assets;

#[derive(Parser)]
#[command(
    name = "mindcrab",
    version,
    about = "Minimal self-hosted Obsidian-style Markdown notebook"
)]
struct Cli {
    #[arg(long, env = "CRAB_VAULT", default_value = "./vault", global = true)]
    vault: PathBuf,
    #[arg(long, env = "CRAB_DATA", global = true)]
    data: Option<PathBuf>,
    #[arg(long, env = "MINDCRAB_HOST", default_value = "0.0.0.0", global = true)]
    host: String,
    #[arg(long, env = "MINDCRAB_PORT", default_value_t = 3436, global = true)]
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
    #[arg(long, env = "MINDCRAB_NO_SEED", global = true, value_parser = BoolishValueParser::new())]
    no_seed: bool,
    #[command(subcommand)]
    cmd: Option<Cmd>,
}

#[derive(Subcommand)]
enum Cmd {
    Serve,
    Reindex,
    Token,
}

fn seed_if_empty(app: &App) -> Result<()> {
    if app.idx().count()? > 0 {
        return Ok(());
    }
    let _ = app.write_note("Welcome.md", seed::WELCOME, None, "seed");
    let tdir = &app.settings.templates_dir;
    for (name, body) in [
        ("Daily", seed::TEMPLATE_DAILY),
        ("Meeting", seed::TEMPLATE_MEETING),
    ] {
        let _ = app.write_note(&format!("{tdir}/{name}.md"), body, None, "seed");
    }
    Ok(())
}

type St = State<Arc<BaseState>>;

#[derive(Deserialize)]
struct PathQ {
    path: String,
}

async fn tree(State(st): St) -> ApiResult<Json<Value>> {
    run(&st.app, |app| {
        let idx = app.idx();
        let notes = idx.list(None, false, 1_000_000)?;
        let folders = idx.folders()?;
        let files = idx.all_file_paths()?;
        Ok(Json(json!({
            "notes": notes,
            "folders": folders,
            "files": files,
        })))
    })
    .await
}

async fn get_note(State(st): St, Query(q): Query<PathQ>) -> ApiResult<Json<Value>> {
    run(&st.app, move |app| {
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
    run(&st.app, move |app| {
        Ok(Json(
            serde_json::to_value(app.write_note(
                &r.path,
                &r.content,
                r.expected_hash.as_deref(),
                "web",
            )?)
            .unwrap(),
        ))
    })
    .await
}

#[derive(Deserialize)]
struct CreateNote {
    path: String,
    #[serde(default)]
    content: String,
}

async fn create_note(State(st): St, Json(r): Json<CreateNote>) -> ApiResult<Json<Value>> {
    run(&st.app, move |app| {
        Ok(Json(
            serde_json::to_value(app.create_note(&r.path, &r.content, "web")?).unwrap(),
        ))
    })
    .await
}

async fn delete_note(State(st): St, Query(q): Query<PathQ>) -> ApiResult<Json<Value>> {
    run(&st.app, move |app| {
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
    run(&st.app, move |app| {
        let (path, updated) = app.rename_note(&r.from, &r.to, "web")?;
        Ok(Json(json!({"path": path, "updated_links": updated})))
    })
    .await
}

async fn rename_folder(State(st): St, Json(r): Json<RenameReq>) -> ApiResult<Json<Value>> {
    run(&st.app, move |app| {
        let (folder, moved, updated) = app.rename_folder(&r.from, &r.to, "web")?;
        Ok(Json(
            json!({"folder": folder, "moved": moved, "updated_links": updated}),
        ))
    })
    .await
}

#[derive(Deserialize)]
struct AppendReq {
    path: String,
    text: String,
    heading: Option<String>,
}

async fn append(State(st): St, Json(r): Json<AppendReq>) -> ApiResult<Json<Value>> {
    run(&st.app, move |app| {
        Ok(Json(
            serde_json::to_value(app.append(&r.path, &r.text, r.heading.as_deref(), "web")?)
                .unwrap(),
        ))
    })
    .await
}

#[derive(Deserialize)]
struct FolderReq {
    path: String,
}

async fn create_folder(State(st): St, Json(r): Json<FolderReq>) -> ApiResult<Json<Value>> {
    run(&st.app, move |app| {
        Ok(Json(json!({"path": app.create_folder(&r.path)?})))
    })
    .await
}

async fn delete_folder(State(st): St, Query(q): Query<PathQ>) -> ApiResult<Json<Value>> {
    run(&st.app, move |app| {
        app.delete_folder(&q.path)?;
        Ok(Json(json!({"ok": true})))
    })
    .await
}

#[derive(Deserialize)]
struct SearchQ {
    q: String,
    #[serde(default = "default_limit")]
    limit: usize,
}

fn default_limit() -> usize {
    40
}

async fn search(State(st): St, Query(q): Query<SearchQ>) -> ApiResult<Json<Value>> {
    run(&st.app, move |app| {
        Ok(Json(
            serde_json::to_value(app.search(&q.q, q.limit)?).unwrap(),
        ))
    })
    .await
}

async fn links(State(st): St, Query(q): Query<PathQ>) -> ApiResult<Json<Value>> {
    run(&st.app, move |app| {
        let p = Vault::clean_note(&q.path).map_err(|e| AppError::BadRequest(e.to_string()))?;
        let idx = app.idx();
        let backlinks = idx.backlinks(&p)?;
        let outgoing = idx.outgoing(&p)?;
        let unlinked = idx.unlinked_mentions(&p, 20)?;
        Ok(Json(json!({
            "backlinks": backlinks,
            "outgoing": outgoing,
            "unlinked": unlinked,
        })))
    })
    .await
}

async fn tags(State(st): St) -> ApiResult<Json<Value>> {
    run(&st.app, |app| {
        let items: Vec<Value> = app
            .idx()
            .tag_counts()?
            .into_iter()
            .map(|(tag, count)| json!({"tag": tag, "count": count}))
            .collect();
        Ok(Json(json!({"tags": items})))
    })
    .await
}

async fn graph(State(st): St) -> ApiResult<Json<Value>> {
    run(&st.app, |app| {
        Ok(Json(serde_json::to_value(app.idx().graph()?).unwrap()))
    })
    .await
}

async fn history(State(st): St, Query(q): Query<PathQ>) -> ApiResult<Json<Value>> {
    run(&st.app, move |app| {
        let p = Vault::clean_note(&q.path).map_err(|e| AppError::BadRequest(e.to_string()))?;
        Ok(Json(json!({"revisions": app.idx().revisions(&p)?})))
    })
    .await
}

#[derive(Deserialize)]
struct IdQ {
    id: i64,
}

async fn revision(State(st): St, Query(q): Query<IdQ>) -> ApiResult<Json<Value>> {
    run(&st.app, move |app| {
        let (path, content) = app
            .idx()
            .revision(q.id)?
            .ok_or_else(|| AppError::NotFound("revision not found".into()))?;
        Ok(Json(json!({"id": q.id, "path": path, "content": content})))
    })
    .await
}

#[derive(Deserialize)]
struct RestoreReq {
    id: i64,
}

async fn restore(State(st): St, Json(r): Json<RestoreReq>) -> ApiResult<Json<Value>> {
    run(&st.app, move |app| {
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
    run(&st.app, move |app| {
        Ok(Json(json!({"html": app.render(&r.path, &r.content)?})))
    })
    .await
}

#[derive(Deserialize)]
struct PreviewQ {
    path: String,
    anchor: Option<String>,
}

async fn preview(State(st): St, Query(q): Query<PreviewQ>) -> ApiResult<Json<Value>> {
    run(&st.app, move |app| {
        Ok(Json(
            json!({"html": app.preview(&q.path, q.anchor.as_deref())?}),
        ))
    })
    .await
}

async fn resolve(State(st): St, Query(q): Query<PathQ>) -> ApiResult<Json<Value>> {
    run(&st.app, move |app| {
        Ok(Json(json!({"path": app.find_note(&q.path).ok()})))
    })
    .await
}

#[derive(Deserialize)]
struct UploadQ {
    name: String,
}

async fn upload(State(st): St, Query(q): Query<UploadQ>, body: Bytes) -> ApiResult<Json<Value>> {
    run(&st.app, move |app| {
        let path = app.upload(&q.name, &body)?;
        Ok(Json(json!({"path": path})))
    })
    .await
}

async fn file(State(st): St, Path(path): Path<String>, _headers: HeaderMap) -> ApiResult<Response> {
    let p = path.clone();
    let bytes = run(&st.app, move |app| app.read_file(&p)).await?;
    let mime = mime_guess::from_path(&path).first_or_octet_stream();
    let mut r = (
        StatusCode::OK,
        [(header::CONTENT_TYPE, mime.as_ref().to_string())],
        bytes,
    )
        .into_response();
    r.headers_mut().insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    Ok(r)
}

async fn templates(State(st): St) -> ApiResult<Json<Value>> {
    run(&st.app, |app| {
        Ok(Json(json!({"templates": app.templates()? })))
    })
    .await
}

#[derive(Deserialize)]
struct RenderTplReq {
    template: String,
    title: String,
}

async fn render_template(State(st): St, Json(r): Json<RenderTplReq>) -> ApiResult<Json<Value>> {
    run(&st.app, move |app| {
        Ok(Json(
            json!({"content": app.render_template_note(&r.template, &r.title)?}),
        ))
    })
    .await
}

fn router(base: Arc<BaseState>) -> Router {
    let protected = Router::new()
        .route("/tree", get(tree))
        .route(
            "/note",
            get(get_note)
                .put(put_note)
                .post(create_note)
                .delete(delete_note),
        )
        .route("/note/rename", post(rename_note))
        .route("/folder", post(create_folder).delete(delete_folder))
        .route("/folder/rename", post(rename_folder))
        .route("/append", post(append))
        .route("/search", get(search))
        .route("/links", get(links))
        .route("/tags", get(tags))
        .route("/graph", get(graph))
        .route("/history", get(history))
        .route("/revision", get(revision))
        .route("/restore", post(restore))
        .route("/render", post(render))
        .route("/preview", get(preview))
        .route("/resolve", get(resolve))
        .route(
            "/upload",
            post(upload).layer(DefaultBodyLimit::max(
                crab_core::vault::MAX_FILE_BYTES + 1024 * 1024,
            )),
        )
        .route("/file/{*path}", get(file))
        .route("/templates", get(templates))
        .route("/template/render", post(render_template))
        .with_state(base.clone());

    let api = mount_api(base, protected, &["/tree", "/tags", "/graph"]);
    finish_router(
        Router::new()
            .nest("/api", api)
            .merge(assets::routes::<Assets>()),
        crab_core::vault::MAX_FILE_BYTES + 1024 * 1024,
    )
}

fn main() -> Result<()> {
    let cli = Cli::parse();
    tracing_subscriber::fmt()
        .with_writer(std::io::stderr)
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "mindcrab=info,tower_http=warn".into()),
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

    let app = Arc::new(App::open(&vault, data, settings)?);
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
    let (changed, removed) = app.full_sync()?;
    if !cli.no_seed {
        seed_if_empty(&app)?;
    }
    tracing::info!(
        "vault {} — {} notes ({changed} indexed, {removed} removed)",
        app.vault.root().display(),
        app.idx().count()?
    );
    if is_new {
        tracing::warn!(
            "generated login token (saved in {}/mindcrab_token): {web_token}",
            app.data_dir.display()
        );
    }
    watch::spawn(app.clone());
    watch::spawn_periodic(app.clone(), Duration::from_secs(300));
    let base = BaseState::new(
        app,
        HttpConfig {
            app_name: "mindcrab",
            web_token,
            cookie_secure: cli.cookie_secure,
            links: AppLinks::from_env(),
        },
    );
    serve(router(base), &cli.host, cli.port, "MindCrab")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn seed_creates_starter_notes_once() {
        let d = tempfile::tempdir().unwrap();
        let a = App::open(d.path(), None, Settings::default()).unwrap();
        seed_if_empty(&a).unwrap();
        assert!(a.vault.exists("Welcome.md"));
        let count = a.idx().count().unwrap();
        assert!(count >= 3);
        seed_if_empty(&a).unwrap();
        assert_eq!(a.idx().count().unwrap(), count);
    }
}
