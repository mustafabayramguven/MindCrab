pub mod assets;
pub mod auth;
pub mod error;
pub mod etag;
pub mod events;
pub mod files;
pub mod switcher;

use axum::Router;
use axum::http::Request;
use axum::middleware;
use axum::routing::{get, post};
use crab_core::App;
use std::sync::Arc;
use tower_http::compression::CompressionLayer;
use tower_http::trace::TraceLayer;

pub use auth::{COOKIE, Limiter, bearer, client_key, eq, too_many};
pub use error::{ApiError, ApiResult, run};
pub use switcher::AppLinks;

/// Common configuration shared by every sub-application server.
#[derive(Clone)]
pub struct HttpConfig {
    pub app_name: &'static str,
    pub web_token: String,
    pub cookie_secure: bool,
    pub links: AppLinks,
}

/// Shared Axum state base wrapped inside every sub-application.
pub struct BaseState {
    pub app: Arc<App>,
    pub cfg: HttpConfig,
    pub login_limit: Limiter,
    pub list_tags: std::sync::Mutex<
        std::collections::HashMap<&'static str, (etag::Gen, axum::http::HeaderValue)>,
    >,
}

impl BaseState {
    pub fn new(app: Arc<App>, cfg: HttpConfig) -> Arc<Self> {
        Arc::new(Self {
            app,
            cfg,
            login_limit: Limiter::new(),
            list_tags: std::sync::Mutex::new(std::collections::HashMap::new()),
        })
    }
}

/// Any HTTP state that can hand out the shared vault [`App`]. Feature crates write their
/// handlers against this, so the same router serves the full MindCrab app and the
/// feature's own standalone binary.
pub trait Host: Send + Sync + 'static {
    fn core(&self) -> &Arc<App>;
}

impl Host for BaseState {
    fn core(&self) -> &Arc<App> {
        &self.app
    }
}

/// Builds the common `/api` auth, health, session, SSE and ETag layers around an
/// app-specific protected API router (whose state is `S` — or pre-wired `Router<()>`).
pub fn mount_api(
    base: Arc<BaseState>,
    protected_api: Router,
    gen_routes: &'static [&'static str],
) -> Router {
    let base_routes = Router::new()
        .route("/session", get(events::session_info))
        .route("/events", get(events::sse_events))
        .with_state(base.clone());

    let protected = protected_api
        .merge(base_routes)
        .layer(middleware::from_fn_with_state(
            (base.clone(), gen_routes),
            etag::etag_middleware,
        ))
        .layer(middleware::from_fn_with_state(
            base.clone(),
            auth::require_auth,
        ));

    let public = Router::new()
        .route("/login", post(auth::login))
        .route("/logout", post(auth::logout))
        .route("/health", get(|| async { "ok" }))
        .with_state(base);

    Router::new().merge(protected).merge(public)
}

/// Applies standard compression, tracing and body-size layers to a sub-application router.
pub fn finish_router(router: Router, max_body_bytes: usize) -> Router {
    router
        .layer(axum::extract::DefaultBodyLimit::max(max_body_bytes))
        .layer(CompressionLayer::new().gzip(true).br(true))
        .layer(
            TraceLayer::new_for_http().make_span_with(|req: &Request<_>| {
                let uri = req.uri();
                let masked = match uri.path().strip_prefix("/mcp/") {
                    Some(rest) if !rest.is_empty() => "/mcp/<token>".to_string(),
                    _ => uri.to_string(),
                };
                tracing::debug_span!(
                    "request",
                    method = %req.method(),
                    uri = %masked,
                    version = ?req.version(),
                )
            }),
        )
}

/// Standard graceful shutdown signal handler (Ctrl+C / SIGTERM).
pub async fn shutdown() {
    let ctrl_c = async {
        let _ = tokio::signal::ctrl_c().await;
    };
    #[cfg(unix)]
    let term = async {
        if let Ok(mut s) = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
        {
            s.recv().await;
        }
    };
    #[cfg(not(unix))]
    let term = std::future::pending::<()>();
    tokio::select! { _ = ctrl_c => {}, _ = term => {} }
    tracing::info!("shutting down");
}

/// Serves an Axum router with `ConnectInfo<SocketAddr>` so per-client rate limiting works.
pub fn serve(router: Router, host: &str, port: u16, label: &str) -> anyhow::Result<()> {
    let addr = format!("{host}:{port}");
    let label = label.to_string();
    tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()?
        .block_on(async move {
            let listener = tokio::net::TcpListener::bind(&addr).await?;
            tracing::info!("{label} listening on http://{addr}");
            axum::serve(
                listener,
                router.into_make_service_with_connect_info::<std::net::SocketAddr>(),
            )
            .with_graceful_shutdown(shutdown())
            .await?;
            Ok(())
        })
}
