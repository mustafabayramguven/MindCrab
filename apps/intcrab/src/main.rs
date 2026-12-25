use intcrab::{app, embed, hook, mcp, scope, server};

use anyhow::Result;
use app::{App, Settings};
use clap::builder::BoolishValueParser;
use clap::{Parser, Subcommand};
use crab_core::watch;
use rust_embed::RustEmbed;
use std::io::{BufRead, Write};
use std::path::PathBuf;
use std::sync::Arc;

#[derive(RustEmbed)]
#[folder = "web/"]
struct Assets;

#[derive(Parser)]
#[command(
    name = "intcrab",
    version,
    about = "AI memory, MCP server, review, hooks and semantic search for MindCrab vaults"
)]
struct Cli {
    #[arg(long, env = "CRAB_VAULT", default_value = "./vault", global = true)]
    vault: PathBuf,
    #[arg(long, env = "CRAB_DATA", global = true)]
    data: Option<PathBuf>,
    #[arg(long, env = "INTCRAB_HOST", default_value = "0.0.0.0", global = true)]
    host: String,
    #[arg(long, env = "INTCRAB_PORT", default_value_t = 3437, global = true)]
    port: u16,
    #[arg(long, env = "CRAB_TOKEN", hide_env_values = true, global = true)]
    token: Option<String>,
    #[arg(
        long,
        env = "MINDCRAB_MCP_TOKEN",
        hide_env_values = true,
        global = true
    )]
    mcp_token: Option<String>,
    #[arg(long, env = "MINDCRAB_MCP_READ_ONLY", global = true, value_parser = BoolishValueParser::new())]
    mcp_read_only: bool,
    #[arg(long, env = "MINDCRAB_REVIEW_REMEMBER", global = true, value_parser = BoolishValueParser::new())]
    review_remember: bool,
    #[arg(long, env = "MINDCRAB_AUTO_CAPTURE", global = true, value_parser = BoolishValueParser::new())]
    auto_capture: bool,
    #[arg(long, env = "MINDCRAB_MEMORY_PROFILE", global = true)]
    memory_profile: Option<String>,
    #[arg(
        long,
        env = "MINDCRAB_MEMORY_BUDGET",
        default_value_t = 400,
        global = true
    )]
    memory_budget: usize,
    #[arg(
        long,
        env = "MINDCRAB_MEMORY_LIMIT",
        default_value_t = 5,
        global = true
    )]
    memory_limit: usize,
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
        env = "MINDCRAB_MEMORY_DIR",
        default_value = "Memory",
        global = true
    )]
    memory_dir: String,
    #[arg(
        long,
        env = "MINDCRAB_TEMPLATES_DIR",
        default_value = "Templates",
        global = true
    )]
    templates_dir: String,
    #[arg(long, env = "MINDCRAB_EMBED_URL", global = true)]
    embed_url: Option<String>,
    #[arg(
        long,
        env = "MINDCRAB_EMBED_KEY",
        hide_env_values = true,
        global = true
    )]
    embed_key: Option<String>,
    #[arg(long, env = "MINDCRAB_EMBED_MODEL", global = true)]
    embed_model: Option<String>,
    #[arg(
        long,
        env = "MINDCRAB_EMBED_QUERY_PREFIX",
        default_value = "",
        global = true
    )]
    embed_query_prefix: String,
    #[arg(
        long,
        env = "MINDCRAB_EMBED_DOC_PREFIX",
        default_value = "",
        global = true
    )]
    embed_doc_prefix: String,
    #[arg(long, env = "MINDCRAB_EMBED_DIMS", global = true)]
    embed_dims: Option<usize>,
    #[arg(
        long,
        env = "MINDCRAB_EMBED_BATCH",
        default_value_t = 32,
        global = true
    )]
    embed_batch: usize,
    #[arg(
        long,
        env = "MINDCRAB_EMBED_MIN_SCORE",
        default_value_t = 0.0,
        global = true
    )]
    embed_min_score: f32,
    #[command(subcommand)]
    cmd: Option<Cmd>,
}

#[derive(Subcommand)]
enum Cmd {
    Serve,
    Mcp,
    Reindex,
    Token,
    Hook {
        event: String,
        #[arg(long, env = "MINDCRAB_URL")]
        url: Option<String>,
        #[arg(long, env = "MINDCRAB_HOOK_TOKEN", hide_env_values = true)]
        hook_token: Option<String>,
        #[arg(long, env = "MINDCRAB_PROJECT")]
        project: Option<String>,
        #[arg(long, env = "MINDCRAB_HOOK_BUDGET", default_value_t = 150)]
        budget: usize,
        #[arg(long)]
        plain: bool,
    },
    HookConfig {
        #[arg(default_value = "claude")]
        client: String,
    },
}

fn main() -> Result<()> {
    let cli = Cli::parse();
    tracing_subscriber::fmt()
        .with_writer(std::io::stderr)
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "intcrab=info,tower_http=warn".into()),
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
        memory_dir: cli.memory_dir.trim_matches('/').to_string(),
        templates_dir: cli.templates_dir.trim_matches('/').to_string(),
        memory_budget: cli.memory_budget.clamp(50, 8000),
        memory_limit: cli.memory_limit.clamp(1, 50),
        ..Default::default()
    };
    let embedder = match (
        cli.embed_url.as_deref().filter(|u| !u.trim().is_empty()),
        cli.embed_model.as_deref().filter(|m| !m.trim().is_empty()),
    ) {
        (Some(url), Some(model)) => {
            let mut c = embed::EmbedConfig::new(url, cli.embed_key.clone(), model);
            c.query_prefix = cli.embed_query_prefix.clone();
            c.doc_prefix = cli.embed_doc_prefix.clone();
            c.dims = cli.embed_dims;
            c.batch = cli.embed_batch.clamp(1, 256);
            c.min_score = cli.embed_min_score;
            Some(embed::Embedder::new(c))
        }
        (Some(_), None) | (None, Some(_)) => {
            anyhow::bail!(
                "set both MINDCRAB_EMBED_URL and MINDCRAB_EMBED_MODEL to enable semantic search"
            )
        }
        _ => None,
    };

    if let Some(Cmd::HookConfig { client }) = &cli.cmd {
        let exe = std::env::current_exe()
            .map(|p| p.display().to_string())
            .unwrap_or_else(|_| "intcrab".into());
        println!(
            "{}",
            serde_json::to_string_pretty(&hook::config(client, &exe))?
        );
        return Ok(());
    }
    if let Some(Cmd::Hook {
        event,
        url,
        hook_token,
        project,
        budget,
        plain,
    }) = &cli.cmd
    {
        let mut input = String::new();
        let _ = std::io::Read::read_to_string(&mut std::io::stdin(), &mut input);
        let opts = hook::Opts {
            project: project.clone(),
            budget: (*budget).clamp(30, 1000),
            plain: *plain,
        };
        let token = hook_token.clone().or_else(|| cli.mcp_token.clone());
        let out = match url.as_deref().filter(|u| !u.trim().is_empty()) {
            Some(u) => {
                let Some(token) = token.filter(|t| !t.trim().is_empty()) else {
                    eprintln!("intcrab hook: set MINDCRAB_HOOK_TOKEN for MINDCRAB_URL");
                    return Ok(());
                };
                hook::run(
                    event,
                    &input,
                    &hook::Backend::Remote {
                        url: u.to_string(),
                        token,
                    },
                    &opts,
                )
            }
            None => {
                let app = match App::open(&vault, data, settings) {
                    Ok(a) => a,
                    Err(e) => {
                        eprintln!("intcrab hook: {e:#}");
                        return Ok(());
                    }
                };
                let _ = app.full_sync();
                let profile = cli
                    .memory_profile
                    .as_deref()
                    .and_then(scope::Profile::parse)
                    .unwrap_or_else(|| {
                        scope::Profile::from_flags(cli.review_remember, cli.auto_capture)
                    });
                hook::run(event, &input, &hook::Backend::Local(&app, profile), &opts)
            }
        };
        if let Some(o) = out {
            println!("{o}");
        }
        return Ok(());
    }
    if matches!(cli.cmd, Some(Cmd::Reindex)) {
        let app = App::open(&vault, data, settings)?.with_embedder(embedder);
        let (c, r) = app.sync(true)?;
        eprintln!("reindexed {c} notes, removed {r}");
        return Ok(());
    }

    let app = Arc::new(App::open(&vault, data, settings)?.with_embedder(embedder));
    if app.semantic_enabled() && !matches!(cli.cmd, Some(Cmd::Token)) {
        app.set_waker(embed::spawn_worker(app.clone()));
    }
    let (web_token, web_new) = app::ensure_token(&app.data_dir, env_tok, "MINDCRAB_TOKEN")?;
    let mcp_token = match cli.mcp_token.clone().filter(|t| !t.trim().is_empty()) {
        Some(t) => app::ensure_token(&app.data_dir, Some(t), "MINDCRAB_MCP_TOKEN")?.0,
        None => web_token.clone(),
    };
    let profile = match cli
        .memory_profile
        .as_deref()
        .filter(|p| !p.trim().is_empty())
    {
        Some(p) => scope::Profile::parse(p).ok_or_else(|| {
            anyhow::anyhow!("MINDCRAB_MEMORY_PROFILE must be manual, review, smart or autonomous")
        })?,
        None => scope::Profile::from_flags(cli.review_remember, cli.auto_capture),
    };

    match cli.cmd.unwrap_or(Cmd::Serve) {
        Cmd::Token => {
            println!("web token: {web_token}");
            println!("mcp token: {mcp_token}");
            Ok(())
        }
        Cmd::Mcp => {
            app.full_sync()?;
            stdio(app, cli.mcp_read_only, profile)
        }
        Cmd::Serve => {
            app.full_sync()?;
            if web_new {
                tracing::warn!(
                    "generated a login token: read it from {}/mindcrab_token or with `intcrab token`",
                    app.data_dir.display()
                );
            }
            watch::spawn(app.core_arc());
            watch::spawn_periodic(app.core_arc(), std::time::Duration::from_secs(300));
            let st = server::shared(
                app,
                server::Config {
                    mcp_token,
                    mcp_read_only: cli.mcp_read_only,
                    mcp_profile: profile,
                },
                web_token,
                cli.cookie_secure,
            );
            crab_http::serve(server::router::<Assets>(st), &cli.host, cli.port, "IntCrab")
        }
        Cmd::Reindex | Cmd::Hook { .. } | Cmd::HookConfig { .. } => unreachable!(),
    }
}

fn stdio(app: Arc<App>, read_only: bool, profile: scope::Profile) -> Result<()> {
    let mut session = mcp::Session::new(
        scope::Scope::full("stdio", read_only, false).with_profile(profile),
        false,
    );
    session.client = "stdio".into();
    let stdin = std::io::stdin();
    let mut stdout = std::io::stdout().lock();
    for line in stdin.lock().lines() {
        let line = line?;
        if line.trim().is_empty() {
            continue;
        }
        let reply = match serde_json::from_str(&line) {
            Ok(msg) => {
                // Nothing watches the vault here: pick up edits (a new `ai: false`!) first.
                if let Err(e) = app.full_sync() {
                    tracing::warn!("sync: {e:#}");
                }
                mcp::handle(&app, &mut session, msg)
            }
            Err(e) => Some(
                serde_json::json!({"jsonrpc":"2.0","id":null,"error":{"code":-32700,"message":format!("parse error: {e}")}}),
            ),
        };
        if let Some(r) = reply {
            writeln!(stdout, "{r}")?;
            stdout.flush()?;
        }
    }
    Ok(())
}
