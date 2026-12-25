//! TideCrab's own small web side: login, a status page, OAuth connect/callback.

use crate::{Platform, Social};
use axum::extract::{Form, Path, Query, Request, State as AxState};
use axum::http::{Extensions, HeaderMap, HeaderValue, Method, StatusCode, header};
use axum::middleware::{self, Next};
use axum::response::{Html, IntoResponse, Redirect, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use crab_http::sessions::SESSION_SECS;
use crab_http::{
    Limiter, Sessions, bearer, client_key, cross_site, cross_site_denied, eq, secure_cookie,
    too_many,
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::sync::Arc;

const COOKIE: &str = "tidecrab_session";
/// Ties a platform login to the browser that started it.
const OAUTH_COOKIE: &str = "tidecrab_oauth";

pub struct State {
    /// Login token for this page and its API.
    pub token: String,
    pub cookie_secure: bool,
    pub limiter: Limiter,
    pub sessions: Sessions,
    /// `None` when no platform is set up yet.
    pub social: Option<Arc<Social>>,
    /// Why notes can't be written yet (no MindCrab key or folder set).
    pub target_error: Option<String>,
}

type St = AxState<Arc<State>>;

pub fn router(st: Arc<State>) -> Router {
    let private = Router::new()
        .route("/", get(page))
        .route("/api/status", get(status))
        .route("/refresh", post(refresh))
        .route("/connect/{platform}", get(connect))
        .route("/disconnect/{platform}", post(disconnect))
        .route("/logout", post(logout))
        .layer(middleware::from_fn_with_state(st.clone(), require_auth));
    let public = Router::new()
        .route("/login", get(login_page).post(login))
        .route("/callback/{platform}", get(callback))
        .route("/health", get(|| async { "ok" }))
        .route("/api/health", get(|| async { "ok" }));
    private
        .merge(public)
        .layer(middleware::map_response(security_headers))
        .with_state(st)
}

async fn security_headers(mut r: Response) -> Response {
    for (name, value) in [
        (
            header::CONTENT_SECURITY_POLICY,
            "default-src 'none'; style-src 'unsafe-inline'; form-action 'self'; base-uri 'none'; frame-ancestors 'none'",
        ),
        (header::X_FRAME_OPTIONS, "DENY"),
        (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
        (header::REFERRER_POLICY, "no-referrer"),
        (header::CACHE_CONTROL, "no-store"),
    ] {
        r.headers_mut()
            .insert(name, HeaderValue::from_static(value));
    }
    r
}

fn set_cookie(r: &mut Response, cookie: &str) {
    if let Ok(v) = HeaderValue::from_str(cookie) {
        r.headers_mut().append(header::SET_COOKIE, v);
    }
}

fn secure(st: &State, h: &HeaderMap) -> &'static str {
    if secure_cookie(st.cookie_secure, h) {
        "; Secure"
    } else {
        ""
    }
}

fn session_cookie(st: &State, h: &HeaderMap) -> anyhow::Result<String> {
    Ok(format!(
        "{COOKIE}={}; Path=/; HttpOnly; SameSite=Strict; Max-Age={SESSION_SECS}{}",
        st.sessions.create()?,
        secure(st, h)
    ))
}

fn cookie(headers: &HeaderMap, name: &str) -> Option<String> {
    headers
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(';'))
        .find_map(|c| {
            c.trim()
                .strip_prefix(name)?
                .strip_prefix('=')
                .map(str::to_string)
        })
}

async fn require_auth(AxState(st): St, req: Request, next: Next) -> Response {
    let header = bearer(req.headers()).map(str::to_string);
    let cookie = cookie(req.headers(), COOKIE);
    let html = wants_html(req.headers()) || req.method() == Method::GET;
    if header.is_none() && cookie.is_none() {
        return denied(html);
    }
    let who = client_key(req.extensions(), req.headers());
    if let Err(wait) = st.limiter.check(&who) {
        return too_many(wait);
    }
    if header.as_deref().is_some_and(|t| eq(t, &st.token)) {
        return next.run(req).await;
    }
    // Browsers that logged in before sessions existed hold the token itself.
    let old = cookie.as_deref().is_some_and(|t| eq(t, &st.token));
    if !old && !cookie.as_deref().is_some_and(|t| st.sessions.valid(t)) {
        for t in header.iter().chain(&cookie) {
            st.limiter.fail(&who, t);
        }
        return denied(html);
    }
    // Starting a platform login is a GET, but not one for other sites to send people to.
    let method = if req.uri().path().starts_with("/connect/") {
        &Method::POST
    } else {
        req.method()
    };
    if cross_site(method, req.headers()) {
        return cross_site_denied();
    }
    let swap = (old && req.uri().path() == "/")
        .then(|| session_cookie(&st, req.headers()).ok())
        .flatten();
    let mut res = next.run(req).await;
    if let Some(c) = swap {
        set_cookie(&mut res, &c);
    }
    res
}

fn denied(html: bool) -> Response {
    if html {
        Redirect::to("/login").into_response()
    } else {
        (
            StatusCode::UNAUTHORIZED,
            Json(json!({"error": "login required"})),
        )
            .into_response()
    }
}

async fn login_page() -> Response {
    Html(shell(
        "<h1>TideCrab</h1><form class=\"card\" method=\"post\" action=\"/login\">\
<p>Giriş anahtarı (<code>TIDECRAB_TOKEN</code>)</p>\
<p><input type=\"password\" name=\"token\" autocomplete=\"current-password\" required style=\"width:100%;font:inherit;padding:.4rem\"></p>\
<button class=\"primary\">Giriş</button></form>",
    ))
    .into_response()
}

#[derive(Deserialize)]
struct LoginForm {
    token: String,
}

async fn login(
    AxState(st): St,
    ext: Extensions,
    headers: HeaderMap,
    Form(f): Form<LoginForm>,
) -> Response {
    if cross_site(&Method::POST, &headers) {
        return cross_site_denied();
    }
    let who = client_key(&ext, &headers);
    if let Err(wait) = st.limiter.check(&who) {
        return too_many(wait);
    }
    if !eq(f.token.trim(), &st.token) {
        st.limiter.fail(&who, &f.token);
        return page_msg(StatusCode::UNAUTHORIZED, "Anahtar yanlış.");
    }
    st.limiter.clear(&who);
    match session_cookie(&st, &headers) {
        Ok(c) => {
            let mut r = Redirect::to("/").into_response();
            set_cookie(&mut r, &c);
            r
        }
        Err(e) => {
            tracing::error!("saving the login session: {e:#}");
            page_msg(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Oturum kaydedilemedi (ayrıntı sunucu günlüğünde).",
            )
        }
    }
}

/// Ends the session on the server too, so a copied cookie stops working.
async fn logout(AxState(st): St, headers: HeaderMap) -> Response {
    if let Some(c) = cookie(&headers, COOKIE)
        && let Err(e) = st.sessions.revoke(&c)
    {
        tracing::error!("ending the login session: {e:#}");
        return page_msg(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Oturum kapatılamadı (ayrıntı sunucu günlüğünde).",
        );
    }
    let mut r = Redirect::to("/login").into_response();
    set_cookie(
        &mut r,
        "tidecrab_session=; Path=/; HttpOnly; SameSite=Strict; Max-Age=0",
    );
    r
}

fn esc(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}

fn social(st: &State) -> Result<Arc<Social>, Box<Response>> {
    st.social.clone().ok_or_else(|| {
        Box::new(page_msg(
            StatusCode::NOT_FOUND,
            "Hiçbir platformun anahtarı girilmemiş (docs/tidecrab.md).",
        ))
    })
}

fn platform(p: &str) -> Result<Platform, Box<Response>> {
    Platform::parse(p)
        .ok_or_else(|| Box::new(page_msg(StatusCode::NOT_FOUND, "Bilinmeyen platform.")))
}

fn wants_html(h: &HeaderMap) -> bool {
    h.get(header::ACCEPT)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.contains("text/html"))
}

/// `scheme://host` this request came in on, honouring a reverse proxy's headers.
fn base_url(h: &HeaderMap) -> String {
    let get = |n: &str| {
        h.get(n)
            .and_then(|v| v.to_str().ok())
            .map(|v| v.split(',').next().unwrap_or(v).trim().to_string())
            .filter(|v| !v.is_empty())
    };
    let valid = |h: &String| {
        h.len() <= 255
            && h.bytes()
                .all(|b| b.is_ascii_alphanumeric() || b".-_:[]".contains(&b))
    };
    let host = get("x-forwarded-host")
        .or_else(|| get("host"))
        .filter(valid)
        .unwrap_or_else(|| "localhost".into());
    let local =
        host.starts_with("localhost") || host.starts_with("127.") || host.starts_with("[::1]");
    let proto = get("x-forwarded-proto")
        .filter(|p| p == "http" || p == "https")
        .unwrap_or_else(|| if local { "http" } else { "https" }.into());
    format!("{proto}://{host}")
}

async fn status(AxState(st): St) -> Json<Value> {
    let mut v = match &st.social {
        Some(s) => {
            let mut v = s.status_json();
            v["enabled"] = json!(true);
            v
        }
        None => json!({"enabled": false}),
    };
    v["target_error"] = json!(st.target_error);
    Json(v)
}

async fn refresh(AxState(st): St, headers: HeaderMap) -> Response {
    match social(&st) {
        Ok(s) => s.trigger(),
        Err(r) => return *r,
    }
    if wants_html(&headers) {
        Redirect::to("/").into_response()
    } else {
        Json(json!({"ok": true})).into_response()
    }
}

async fn connect(AxState(st): St, Path(p): Path<String>, headers: HeaderMap) -> Response {
    let (s, p) = match (social(&st), platform(&p)) {
        (Ok(s), Ok(p)) => (s, p),
        (Err(r), _) | (_, Err(r)) => return *r,
    };
    match s.authorize_url(p, &base_url(&headers)) {
        Ok(c) => {
            let mut r = Redirect::to(&c.url).into_response();
            // Lax: the provider sends the browser back here from its own site.
            set_cookie(
                &mut r,
                &format!(
                    "{OAUTH_COOKIE}={}; Path=/callback/{}; HttpOnly; SameSite=Lax; Max-Age=900{}",
                    c.nonce,
                    p.key(),
                    secure(&st, &headers)
                ),
            );
            r
        }
        Err(e) => page_msg(StatusCode::BAD_REQUEST, &format!("{e:#}")),
    }
}

async fn disconnect(AxState(st): St, Path(p): Path<String>, headers: HeaderMap) -> Response {
    let (s, p) = match (social(&st), platform(&p)) {
        (Ok(s), Ok(p)) => (s, p),
        (Err(r), _) | (_, Err(r)) => return *r,
    };
    // Writes to disk.
    let done = tokio::task::spawn_blocking(move || s.disconnect(p)).await;
    if let Some(e) = match done {
        Ok(r) => r.err().map(|e| format!("{e:#}")),
        Err(e) => Some(e.to_string()),
    } {
        return page_msg(StatusCode::INTERNAL_SERVER_ERROR, &e);
    }
    if wants_html(&headers) {
        Redirect::to("/").into_response()
    } else {
        Json(json!({"ok": true})).into_response()
    }
}

#[derive(Deserialize)]
struct CallbackQ {
    code: Option<String>,
    /// TikTok API for Business sends the code as `auth_code`.
    auth_code: Option<String>,
    state: Option<String>,
    error: Option<String>,
    error_description: Option<String>,
}

/// Public: the provider sends the browser back here. Only a `state` we handed out works,
/// and only in the browser that started the login.
async fn callback(
    AxState(st): St,
    Path(p): Path<String>,
    Query(q): Query<CallbackQ>,
    ext: Extensions,
    headers: HeaderMap,
) -> Response {
    let who = client_key(&ext, &headers);
    if let Err(wait) = st.limiter.check(&who) {
        return too_many(wait);
    }
    let Some(s) = st.social.clone() else {
        return page_msg(StatusCode::NOT_FOUND, "Sosyal istatistikler kapalı.");
    };
    let Some(p) = Platform::parse(&p) else {
        return page_msg(StatusCode::NOT_FOUND, "Bilinmeyen platform.");
    };
    if let Some(e) = q.error {
        let d = q.error_description.unwrap_or_default();
        return page_msg(
            StatusCode::BAD_REQUEST,
            &format!("{} bağlanmadı: {e} {d}", p.name()),
        );
    }
    let (Some(code), Some(state)) = (q.code.or(q.auth_code), q.state) else {
        return page_msg(StatusCode::BAD_REQUEST, "Eksik yanıt (code/state yok).");
    };
    let nonce = cookie(&headers, OAUTH_COOKIE).unwrap_or_default();
    let login = match s.returned(p, &state, &nonce) {
        Ok(l) => l,
        Err(e) => {
            st.limiter.fail(&who, &state);
            return page_msg(
                StatusCode::BAD_REQUEST,
                &format!("{} bağlanmadı: {e:#}", p.name()),
            );
        }
    };
    let res = tokio::task::spawn_blocking(move || s.finish(login, &code)).await;
    match res {
        Ok(Ok(name)) => page_msg(
            StatusCode::OK,
            &format!(
                "✓ {} bağlandı ({name}). Veriler birkaç saniye içinde notlara yazılacak.",
                p.name()
            ),
        ),
        Ok(Err(e)) => page_msg(
            StatusCode::BAD_REQUEST,
            &format!("{} bağlanmadı: {e:#}", p.name()),
        ),
        Err(e) => page_msg(StatusCode::INTERNAL_SERVER_ERROR, &e.to_string()),
    }
}

const STYLE: &str = "body{font:15px/1.5 system-ui,sans-serif;max-width:680px;margin:2rem auto;padding:0 1rem;color:#222;background:#fafafa}\
h1{font-size:1.4rem}.card{background:#fff;border:1px solid #ddd;border-radius:10px;padding:1rem;margin:.8rem 0}\
.ok{color:#1a7f37}.err{color:#c62828}.muted{color:#777;font-size:.9em}form{display:inline}\
button,a.btn{font:inherit;padding:.35rem .8rem;border-radius:6px;border:1px solid #bbb;background:#fff;cursor:pointer;text-decoration:none;color:#222}\
a.btn.primary,button.primary{background:#222;color:#fff;border-color:#222}\
@media (prefers-color-scheme:dark){body{background:#151515;color:#ddd}.card{background:#1e1e1e;border-color:#333}button,a.btn{background:#222;color:#ddd;border-color:#444}}";

fn shell(body: &str) -> String {
    format!(
        "<!doctype html><html lang=\"tr\"><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width,initial-scale=1\">\
<title>TideCrab</title><style>{STYLE}</style><body>{body}</body></html>"
    )
}

fn page_msg(code: StatusCode, msg: &str) -> Response {
    let cls = if code.is_success() { "ok" } else { "err" };
    let body = format!(
        "<h1>TideCrab</h1><div class=\"card {cls}\">{}</div><p><a class=\"btn\" href=\"/\">Bağlantılar</a></p>",
        esc(msg)
    );
    (code, Html(shell(&body))).into_response()
}

async fn page(AxState(st): St) -> Response {
    let Some(s) = st.social.clone() else {
        return page_msg(
            StatusCode::OK,
            "Kapalı: en az bir platformun anahtarlarını ortam değişkenlerine ekleyip TideCrab'i yeniden başlat (docs/tidecrab.md).",
        );
    };
    let v = s.status_json();
    let mut body = format!(
        "<h1>TideCrab</h1><p class=\"muted\">Her {} dakikada bir {} içindeki <b>{}/</b> klasörüne yazılır.</p>\
<form method=\"post\" action=\"/refresh\"><button class=\"primary\">Şimdi güncelle</button></form> \
<form method=\"post\" action=\"/logout\"><button>Çıkış</button></form>",
        v["interval_minutes"],
        esc(v["target"].as_str().unwrap_or("")),
        esc(v["dir"].as_str().unwrap_or(""))
    );
    if let Some(e) = &st.target_error {
        body.push_str(&format!("<div class=\"card err\">{}</div>", esc(e)));
    }
    for p in Platform::ALL {
        let x = &v["platforms"][p.key()];
        let mut card = format!("<div class=\"card\"><b>{}</b> ", p.name());
        if !x["configured"].as_bool().unwrap_or(false) {
            card.push_str("<span class=\"muted\">anahtar girilmemiş</span>");
        } else if x["connected"].as_bool().unwrap_or(false) {
            card.push_str(&format!(
                "<span class=\"ok\">bağlı</span> {}",
                esc(x["account"].as_str().unwrap_or(""))
            ));
            let stv = &x["status"];
            if let Some(t) = stv["last_ok"].as_str() {
                card.push_str(&format!(
                    "<div class=\"muted\">Son başarılı çekim: {} · {} içerik</div>",
                    esc(t),
                    stv["items"]
                ));
            }
            if let Some(e) = stv["error"].as_str() {
                card.push_str(&format!("<div class=\"err\">{}</div>", esc(e)));
            }
            for w in stv["warnings"].as_array().into_iter().flatten() {
                card.push_str(&format!(
                    "<div class=\"muted\">⚠ {}</div>",
                    esc(w.as_str().unwrap_or(""))
                ));
            }
            card.push_str(&format!(
                "<p><form method=\"post\" action=\"/disconnect/{0}\"><button>Bağlantıyı kes</button></form> ",
                p.key()
            ));
            if x["can_connect"].as_bool().unwrap_or(false) {
                card.push_str(&format!(
                    "<a class=\"btn\" href=\"/connect/{}\">Yeniden bağla</a>",
                    p.key()
                ));
            }
            card.push_str("</p>");
        } else if x["can_connect"].as_bool().unwrap_or(false) {
            card.push_str(&format!(
                "<span class=\"muted\">bağlı değil</span><p><a class=\"btn primary\" href=\"/connect/{}\">Bağla</a></p>",
                p.key()
            ));
        } else {
            card.push_str("<span class=\"muted\">bağlı değil</span>");
        }
        card.push_str("</div>");
        body.push_str(&card);
    }
    Html(shell(&body)).into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base_url_follows_proxy_headers() {
        let mut h = HeaderMap::new();
        h.insert("host", "127.0.0.1:3436".parse().unwrap());
        assert_eq!(base_url(&h), "http://127.0.0.1:3436");
        h.insert("x-forwarded-host", "notes.example.com".parse().unwrap());
        h.insert("x-forwarded-proto", "https".parse().unwrap());
        assert_eq!(base_url(&h), "https://notes.example.com");
        h.insert("x-forwarded-host", "evil/x?".parse().unwrap());
        h.insert("x-forwarded-proto", "javascript".parse().unwrap());
        assert_eq!(base_url(&h), "http://localhost");
        assert_eq!(esc("<a\"&>"), "&lt;a&quot;&amp;&gt;");
    }
}
