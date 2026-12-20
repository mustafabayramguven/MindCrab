use anyhow::Result;
use axum::extract::{Path, Query, State};
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Json, Router};
use canvascrab::{list_canvases, read_canvas, write_canvas};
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
}

#[derive(Deserialize)]
struct PathQ {
    path: String,
}

#[derive(Deserialize)]
struct PutCanvas {
    path: String,
    content: Value,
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
    run(&st.app, move |app| {
        let raw = read_canvas(app, &q.path)?;
        let data: Value =
            serde_json::from_str(&raw).unwrap_or_else(|_| json!({"nodes":[],"edges":[]}));
        Ok(Json(json!({ "path": q.path, "content": data })))
    })
    .await
}

async fn api_put_canvas(
    State(st): State<Arc<BaseState>>,
    Json(r): Json<PutCanvas>,
) -> ApiResult<Json<Value>> {
    run(&st.app, move |app| {
        let text = serde_json::to_string(&r.content).map_err(anyhow::Error::from)?;
        let path = write_canvas(app, &r.path, &text, "canvascrab")?;
        Ok(Json(json!({ "ok": true, "path": path })))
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

async fn api_file(
    State(st): State<Arc<BaseState>>,
    Path(path): Path<String>,
) -> ApiResult<Response> {
    let p = path.clone();
    let bytes = run(&st.app, move |app| app.read_file(&p)).await?;
    let mime = mime_guess::from_path(&path).first_or_octet_stream();
    Ok((
        StatusCode::OK,
        [(header::CONTENT_TYPE, mime.as_ref().to_string())],
        bytes,
    )
        .into_response())
}

fn router(base: Arc<BaseState>) -> Router {
    let protected = Router::new()
        .route("/canvases", get(api_canvases))
        .route("/canvas", get(api_get_canvas).put(api_put_canvas))
        .route("/notes", get(api_notes))
        .route("/note", get(api_note))
        .route("/file/{*path}", get(api_file))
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
            "generated login token (saved in {}/mindcrab_token): {web_token}",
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
        assert_eq!(
            read_canvas(&a, "Board").unwrap(),
            r#"{"nodes":[],"edges":[]}"#
        );
        let p = write_canvas(&a, "Board", r#"{"nodes":[{"id":"1","type":"text","text":"hi","x":0,"y":0,"width":200,"height":100}],"edges":[]}"#, "test").unwrap();
        assert_eq!(p, "Board.canvas");
        assert!(read_canvas(&a, "Board.canvas").unwrap().contains("\"hi\""));
        assert!(write_canvas(&a, "Bad", r#"{"edges":[]}"#, "test").is_err());
        assert_eq!(list_canvases(&a).unwrap(), vec!["Board.canvas"]);
    }
}
