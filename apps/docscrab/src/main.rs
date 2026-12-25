use docscrab::{api, standalone};

use anyhow::Result;
use axum::Router;
use axum::routing::get;
use clap::builder::BoolishValueParser;
use clap::{Parser, Subcommand};
use crab_collab::CollabHook;
use crab_core::{App, Settings, watch};
use crab_http::{AppLinks, BaseState, HttpConfig, assets, finish_router, mount_api, serve};
use rust_embed::RustEmbed;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

#[derive(RustEmbed)]
#[folder = "web/"]
struct Assets;

#[derive(Parser)]
#[command(
    name = "docscrab",
    version,
    about = "Comments, suggestions, tables, sharing and export for MindCrab vaults"
)]
struct Cli {
    #[arg(long, env = "CRAB_VAULT", default_value = "./vault", global = true)]
    vault: PathBuf,
    #[arg(long, env = "CRAB_DATA", global = true)]
    data: Option<PathBuf>,
    #[arg(long, env = "DOCSCRAB_HOST", default_value = "0.0.0.0", global = true)]
    host: String,
    #[arg(long, env = "DOCSCRAB_PORT", default_value_t = 3440, global = true)]
    port: u16,
    #[arg(long, env = "CRAB_TOKEN", hide_env_values = true, global = true)]
    token: Option<String>,
    #[arg(long, env = "CRAB_COOKIE_SECURE", global = true, value_parser = BoolishValueParser::new())]
    cookie_secure: bool,
    #[command(subcommand)]
    cmd: Option<Cmd>,
}

#[derive(Subcommand)]
enum Cmd {
    Serve,
    Reindex,
    Token,
}

fn router(base: Arc<BaseState>) -> Router {
    let protected = api::routes::<BaseState>()
        .route("/file/{*path}", get(crab_http::files::file::<BaseState>))
        .with_state(base.clone())
        .merge(standalone::routes(base.clone()));
    let public = api::public_routes::<BaseState>().with_state(base.clone());
    let api_router = mount_api(base, protected, &["/notes"]);
    finish_router(
        Router::new()
            .nest("/api", api_router)
            .merge(public)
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
                .unwrap_or_else(|_| "docscrab=info,tower_http=warn".into()),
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
        "docscrab.db",
        Settings::default(),
        Some(Arc::new(CollabHook)),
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
            app_name: "docscrab",
            web_token,
            cookie_secure: cli.cookie_secure,
            links: AppLinks::from_env(),
        },
    );
    serve(router(base), &cli.host, cli.port, "DocsCrab")
}
