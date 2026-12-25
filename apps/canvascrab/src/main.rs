use anyhow::Result;
use axum::extract::{DefaultBodyLimit, Query, State};
use axum::routing::{get, post};
use axum::{Json, Router};
use canvascrab::{board, list_canvases, write_canvas};
use clap::Parser;
use clap::builder::BoolishValueParser;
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

#[derive(RustEmbed)]
#[folder = "web/"]
struct Assets;

#[derive(Parser)]
#[command(
    name = "canvascrab",
    version,
    about = "JSON Canvas infinite board for MindCrab vaults"
)]
struct Cli {
    #[arg(long, env = "CRAB_VAULT", default_value = "./vault")]
    vault: PathBuf,
    #[arg(long, env = "CRAB_DATA")]
    data: Option<PathBuf>,
    #[arg(long, env = "CANVASCRAB_HOST", default_value = "0.0.0.0")]
    host: String,
    #[arg(long, env = "CANVASCRAB_PORT", default_value_t = 3439)]
    port: u16,
    #[arg(long, env = "CRAB_TOKEN", hide_env_values = true)]
    token: Option<String>,
    #[arg(long, env = "CRAB_COOKIE_SECURE", value_parser = BoolishValueParser::new())]
    cookie_secure: bool,
    #[command(subcommand)]
    cmd: Option<Cmd>,
}

/// `serve` is the default; it exists so every app takes the same command line
/// (the shared Dockerfile runs `crab-app serve`).
#[derive(clap::Subcommand)]
enum Cmd {
    Serve,
}

#[derive(Deserialize)]
struct PathQ {
    path: String,
}

#[derive(Deserialize)]
struct PutCanvas {
    path: String,
    content: Value,
    expected_hash: Option<String>,
}

async fn api_canvases(State(st): State<Arc<BaseState>>) -> ApiResult<Json<Value>> {
    run(&st.app, |app| {
        Ok(Json(json!({ "canvases": list_canvases(app)? })))
    })
    .await
}

async fn api_get_canvas(
    State(st): State<Arc<BaseState>>,
    Query(q): Query<PathQ>,
) -> ApiResult<Json<Value>> {
    run(&st.app, move |app| Ok(Json(board(app, &q.path)?))).await
}

async fn api_put_canvas(
    State(st): State<Arc<BaseState>>,
    Json(r): Json<PutCanvas>,
) -> ApiResult<Json<Value>> {
    run(&st.app, move |app| {
        let text = serde_json::to_string(&r.content).map_err(anyhow::Error::from)?;
        let expected = r.expected_hash.as_deref();
        let (path, hash) = write_canvas(app, &r.path, &text, expected, "canvascrab")?;
        Ok(Json(json!({ "path": path, "hash": hash })))
    })
    .await
}

async fn api_notes(State(st): State<Arc<BaseState>>) -> ApiResult<Json<Value>> {
    run(&st.app, |app| {
        let notes = app.idx().list(None, false, 10_000)?;
        Ok(Json(json!({ "notes": notes })))
    })
    .await
}

async fn api_note(
    State(st): State<Arc<BaseState>>,
    Query(q): Query<PathQ>,
) -> ApiResult<Json<Value>> {
    run(&st.app, move |app| {
        let path = app.find_note(&q.path)?;
        Ok(Json(serde_json::to_value(app.read_note(&path)?).unwrap()))
    })
    .await
}

#[derive(Deserialize)]
struct RenderReq {
    path: String,
    content: String,
}

/// Text cards.
async fn api_render(
    State(st): State<Arc<BaseState>>,
    Json(r): Json<RenderReq>,
) -> ApiResult<Json<Value>> {
    run(&st.app, move |app| {
        Ok(Json(json!({ "html": app.render(&r.path, &r.content)? })))
    })
    .await
}

/// Note cards.
async fn api_preview(
    State(st): State<Arc<BaseState>>,
    Query(q): Query<PathQ>,
) -> ApiResult<Json<Value>> {
    run(&st.app, move |app| {
        let path = app.find_note(&q.path)?;
        Ok(Json(json!({
            "path": path,
            "title": app.title_of(&path),
            "html": app.preview(&path, None)?,
        })))
    })
    .await
}

fn router(base: Arc<BaseState>) -> Router {
    let protected = Router::new()
        .route("/canvases", get(api_canvases))
        .route(
            "/canvas",
            get(api_get_canvas)
                .put(api_put_canvas)
                .layer(DefaultBodyLimit::max(crab_core::vault::MAX_NOTE_BYTES)),
        )
        .route("/render", post(api_render))
        .route("/preview", get(api_preview))
        .route("/notes", get(api_notes))
        .route("/note", get(api_note))
        .route("/file/{*path}", get(crab_http::files::file::<BaseState>))
        .with_state(base.clone());

    let api = mount_api(base, protected, &["/canvases"]);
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
                .unwrap_or_else(|_| "canvascrab=info,tower_http=warn".into()),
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

    let app = Arc::new(App::open_with_db(
        &vault,
        data,
        "canvascrab.db",
        Settings::default(),
        None,
    )?);
    app.full_sync()?;
    let (web_token, is_new) = crab_core::ensure_token(&app.data_dir, env_tok, "MINDCRAB_TOKEN")?;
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
            app_name: "canvascrab",
            web_token,
            cookie_secure: cli.cookie_secure,
            links: AppLinks::from_env(),
        },
    );
    serve(router(base), &cli.host, cli.port, "CanvasCrab")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn canvas_roundtrip_and_validation() {
        let d = tempfile::tempdir().unwrap();
        let a =
            App::open_with_db(d.path(), None, "canvascrab.db", Settings::default(), None).unwrap();
        let b = board(&a, "Board").unwrap();
        assert_eq!(
            (&b["content"]["nodes"], &b["hash"]),
            (&json!([]), &json!("new"))
        );
        let text = r#"{"nodes":[{"id":"1","type":"text","text":"hi","x":0,"y":0,"width":200,"height":100}],"edges":[]}"#;
        let (p, hash) = write_canvas(&a, "Board", text, Some("new"), "test").unwrap();
        assert_eq!(p, "Board.canvas");
        let b = board(&a, "Board.canvas").unwrap();
        assert_eq!(b["content"]["nodes"][0]["text"], "hi");
        assert_eq!(b["hash"], json!(hash));
        // A stale copy or a second board of the same name can't replace it.
        let empty = r#"{"nodes":[],"edges":[]}"#;
        for old in ["new", "0000"] {
            assert!(write_canvas(&a, "Board", empty, Some(old), "test").is_err());
        }
        assert!(write_canvas(&a, "Board", empty, Some(&hash), "test").is_ok());
        assert!(write_canvas(&a, "Bad", r#"{"edges":[]}"#, None, "test").is_err());
        // A broken file is an error, not an empty board to be saved over it.
        std::fs::write(d.path().join("Broken.canvas"), "{oops").unwrap();
        assert!(board(&a, "Broken").is_err());
        std::fs::write(d.path().join("Blank.canvas"), "").unwrap();
        assert!(board(&a, "Blank").is_ok());
        assert_eq!(list_canvases(&a).unwrap(), vec!["Board.canvas"]);
    }
}
