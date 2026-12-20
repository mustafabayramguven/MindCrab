//! SocialCrab on its own: the social stats fetcher and its settings page, without the
//! rest of MindCrab. The full `mindcrab` app runs the same code.

use anyhow::{Result, bail};
use clap::Parser;
use clap::builder::BoolishValueParser;
use crab_core::{App, Settings, watch};
use crab_http::{AppLinks, BaseState, Host, HttpConfig, finish_router, mount_api, serve};
use socialcrab::api::{self, SocialHost};
use socialcrab::{Config, Social};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

#[derive(Parser)]
#[command(
    name = "socialcrab",
    version,
    about = "YouTube, Instagram and TikTok stats into MindCrab smart tables"
)]
struct Cli {
    #[arg(long, env = "CRAB_VAULT", default_value = "./vault")]
    vault: PathBuf,
    #[arg(long, env = "CRAB_DATA")]
    data: Option<PathBuf>,
    #[arg(
        long,
        env = "SOCIALCRAB_HOST",
        default_value = "0.0.0.0",
        global = true
    )]
    host: String,
    #[arg(long, env = "SOCIALCRAB_PORT", default_value_t = 3441, global = true)]
    port: u16,
    #[arg(long, env = "CRAB_TOKEN", hide_env_values = true)]
    token: Option<String>,
    #[arg(long, env = "CRAB_COOKIE_SECURE", value_parser = BoolishValueParser::new())]
    cookie_secure: bool,
    #[command(subcommand)]
    cmd: Option<Cmd>,
}

#[derive(clap::Subcommand)]
enum Cmd {
    /// Serve the settings page and fetch on a schedule (default).
    Serve,
    /// Fetch every connected platform once, write the notes and exit.
    Fetch,
}

struct State {
    base: Arc<BaseState>,
    social: Option<Arc<Social>>,
}

impl Host for State {
    fn core(&self) -> &Arc<App> {
        &self.base.app
    }
}

impl SocialHost for State {
    fn social(&self) -> Option<&Arc<Social>> {
        self.social.as_ref()
    }
}

fn router(st: Arc<State>) -> axum::Router {
    let protected = api::routes::<State>().with_state(st.clone());
    let api = mount_api(st.base.clone(), protected, &[]);
    finish_router(
        axum::Router::new()
            .nest("/api", api)
            .merge(api::public_routes::<State>().with_state(st))
            .route(
                "/",
                axum::routing::get(|| async { axum::response::Redirect::to("/api/social/page") }),
            ),
        64 * 1024,
    )
}

fn main() -> Result<()> {
    let cli = Cli::parse();
    tracing_subscriber::fmt()
        .with_writer(std::io::stderr)
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "socialcrab=info,tower_http=warn".into()),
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
        "socialcrab.db",
        Settings::default(),
        None,
    )?);
    app.full_sync()?;
    let cfg = Config::from_env();

    if let Some(Cmd::Fetch) = cli.cmd {
        if !cfg.any() {
            bail!("no platform is set up: see docs/sosyal.md");
        }
        Social::new(app, cfg)?.run_all();
        return Ok(());
    }

    let (web_token, is_new) = crab_core::ensure_token(&app.data_dir, env_tok, "MINDCRAB_TOKEN")?;
    if is_new {
        tracing::warn!(
            "generated login token (saved in {}/mindcrab_token): {web_token}",
            app.data_dir.display()
        );
    }
    watch::spawn(app.clone());
    watch::spawn_periodic(app.clone(), Duration::from_secs(300));
    let social = if cfg.any() {
        let s = Social::new(app.clone(), cfg)?;
        s.spawn();
        Some(s)
    } else {
        tracing::warn!("no platform is set up (docs/sosyal.md); only the page is served");
        None
    };
    let base = BaseState::new(
        app,
        HttpConfig {
            app_name: "socialcrab",
            web_token,
            cookie_secure: cli.cookie_secure,
            links: AppLinks::from_env(),
        },
    );
    serve(
        router(Arc::new(State { base, social })),
        &cli.host,
        cli.port,
        "SocialCrab",
    )
}
