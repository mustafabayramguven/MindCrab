//! TideCrab: pulls YouTube, Instagram and TikTok numbers on a schedule and writes them
//! as smart-table notes, into a MindCrab server (through a connection key) or into a
//! plain folder of Markdown notes.

use anyhow::{Result, bail};
use clap::Parser;
use clap::builder::BoolishValueParser;
use crab_http::{Limiter, Sessions, finish_router, serve};
use std::path::PathBuf;
use std::sync::Arc;
use tidecrab::sink::{self, Sink};
use tidecrab::{Config, Social, web};

#[derive(Parser)]
#[command(
    name = "tidecrab",
    version,
    about = "YouTube, Instagram and TikTok stats into MindCrab smart tables"
)]
struct Cli {
    /// Where TideCrab keeps its own files (platform tokens, login token).
    #[arg(long, env = "TIDECRAB_DATA", default_value = "./data", global = true)]
    data: PathBuf,
    /// MindCrab address, e.g. http://mindcrab:3436
    #[arg(long, env = "TIDECRAB_MINDCRAB_URL", global = true)]
    mindcrab_url: Option<String>,
    /// MindCrab connection key (Settings > Connections), best limited to one folder.
    #[arg(
        long,
        env = "TIDECRAB_MINDCRAB_KEY",
        hide_env_values = true,
        global = true
    )]
    mindcrab_key: Option<String>,
    /// Without MindCrab: write the notes into this folder of Markdown files instead.
    #[arg(long, env = "TIDECRAB_VAULT", global = true)]
    vault: Option<PathBuf>,
    #[arg(long, env = "TIDECRAB_HOST", default_value = "0.0.0.0", global = true)]
    host: String,
    #[arg(long, env = "TIDECRAB_PORT", default_value_t = 3441, global = true)]
    port: u16,
    /// Login token for the page (16+ characters); generated and saved when unset.
    #[arg(long, env = "TIDECRAB_TOKEN", hide_env_values = true, global = true)]
    token: Option<String>,
    #[arg(long, env = "TIDECRAB_COOKIE_SECURE", value_parser = BoolishValueParser::new(), global = true)]
    cookie_secure: bool,
    #[command(subcommand)]
    cmd: Option<Cmd>,
}

#[derive(clap::Subcommand)]
enum Cmd {
    /// Serve the page and fetch on a schedule (default).
    Serve,
    /// Fetch every connected platform once, write the notes and exit.
    Fetch,
}

fn target(cli: &Cli) -> Result<Arc<dyn Sink>> {
    let url = cli
        .mindcrab_url
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let key = cli
        .mindcrab_key
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    match (url, key, &cli.vault) {
        (Some(u), Some(k), _) => Ok(Arc::new(sink::MindCrab::new(u, k)?)),
        (Some(_), None, _) => {
            bail!("TIDECRAB_MINDCRAB_URL is set but TIDECRAB_MINDCRAB_KEY is not")
        }
        (None, Some(_), _) => {
            bail!("TIDECRAB_MINDCRAB_KEY is set but TIDECRAB_MINDCRAB_URL is not")
        }
        (None, None, Some(v)) => Ok(Arc::new(sink::Local::open(
            v,
            cli.data.join("vault-index"),
        )?)),
        (None, None, None) => bail!(
            "nowhere to write: set TIDECRAB_MINDCRAB_URL and TIDECRAB_MINDCRAB_KEY, or TIDECRAB_VAULT (docs/tidecrab.md)"
        ),
    }
}

fn main() -> Result<()> {
    let cli = Cli::parse();
    tracing_subscriber::fmt()
        .with_writer(std::io::stderr)
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "tidecrab=info,tower_http=warn".into()),
        )
        .init();
    std::fs::create_dir_all(&cli.data)?;
    let cfg = Config::from_env();

    if let Some(Cmd::Fetch) = cli.cmd {
        if !cfg.any() {
            bail!("no platform is set up: see docs/tidecrab.md");
        }
        Social::new(target(&cli)?, &cli.data, cfg)?.run_all();
        return Ok(());
    }

    let (token, is_new) = crab_core::ensure_token(&cli.data, cli.token.clone(), "TIDECRAB_TOKEN")?;
    if is_new {
        tracing::warn!(
            "generated a login token: read it from {}/tidecrab_token",
            cli.data.display()
        );
    }
    let (social, target_error) = match (cfg.any(), target(&cli)) {
        (false, _) => {
            tracing::warn!("no platform is set up (docs/tidecrab.md); only the page is served");
            (None, None)
        }
        (true, Err(e)) => {
            tracing::warn!("{e:#}");
            (None, Some(format!("{e:#}")))
        }
        (true, Ok(t)) => {
            let s = Social::new(t, &cli.data, cfg)?;
            s.spawn();
            (Some(s), None)
        }
    };
    let st = Arc::new(web::State {
        cookie_secure: cli.cookie_secure,
        limiter: Limiter::new(),
        sessions: Sessions::new(cli.data.join("web_sessions.json"), &token),
        token,
        social,
        target_error,
    });
    serve(
        finish_router(web::router(st), 64 * 1024),
        &cli.host,
        cli.port,
        "TideCrab",
    )
}
