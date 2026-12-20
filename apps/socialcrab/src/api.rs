//! HTTP side of social stats: status, a small settings page, OAuth connect/callback.
//!
//! Written against [`SocialHost`], so the full MindCrab app and the standalone
//! SocialCrab binary mount the same routes.

use crate::{Platform, Social};
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{Html, IntoResponse, Redirect, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use crab_http::{ApiError, ApiResult, Host};
use serde::Deserialize;
use serde_json::{Value, json};
use std::sync::Arc;

/// HTTP state that may carry a running [`Social`] service (none when no platform is set up).
pub trait SocialHost: Host {
    fn social(&self) -> Option<&Arc<Social>>;
}

type St<S> = State<Arc<S>>;

/// Routes under `/api` (behind login).
pub fn routes<S: SocialHost>() -> Router<Arc<S>> {
    Router::new()
        .route("/social", get(status::<S>))
        .route("/social/page", get(page::<S>))
        .route("/social/refresh", post(refresh::<S>))
        .route("/social/{platform}/connect", get(connect::<S>))
        .route("/social/{platform}/disconnect", post(disconnect::<S>))
}

/// Public routes at the root: the provider sends the browser back here. Only a `state`
/// this server handed out is accepted.
pub fn public_routes<S: SocialHost>() -> Router<Arc<S>> {
    Router::new().route("/social/callback/{platform}", get(callback::<S>))
}

fn esc(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}

fn social<S: SocialHost>(st: &S) -> Result<Arc<Social>, ApiError> {
    st.social().cloned().ok_or_else(|| {
        ApiError(
            StatusCode::NOT_FOUND,
            "social stats are off: set the platform credentials (see docs/sosyal.md)".into(),
        )
    })
}

fn platform(p: &str) -> Result<Platform, ApiError> {
    Platform::parse(p)
        .ok_or_else(|| ApiError(StatusCode::NOT_FOUND, format!("unknown platform '{p}'")))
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
    let host = get("x-forwarded-host")
        .or_else(|| get("host"))
        .unwrap_or_else(|| "localhost".into());
    let local =
        host.starts_with("localhost") || host.starts_with("127.") || host.starts_with("[::1]");
    let proto =
        get("x-forwarded-proto").unwrap_or_else(|| if local { "http" } else { "https" }.into());
    format!("{proto}://{host}")
}

async fn status<S: SocialHost>(State(st): St<S>) -> Json<Value> {
    match st.social() {
        Some(s) => {
            let mut v = s.status_json();
            v["enabled"] = json!(true);
            Json(v)
        }
        None => Json(json!({"enabled": false})),
    }
}

async fn refresh<S: SocialHost>(State(st): St<S>, headers: HeaderMap) -> ApiResult<Response> {
    social(&*st)?.trigger();
    Ok(if wants_html(&headers) {
        Redirect::to("/api/social/page").into_response()
    } else {
        Json(json!({"ok": true})).into_response()
    })
}

async fn connect<S: SocialHost>(
    State(st): St<S>,
    Path(p): Path<String>,
    headers: HeaderMap,
) -> ApiResult<Response> {
    let s = social(&*st)?;
    let p = platform(&p)?;
    match s.authorize_url(p, &base_url(&headers)) {
        Ok(url) => Ok(Redirect::to(&url).into_response()),
        Err(e) => Ok(page_msg(StatusCode::BAD_REQUEST, &format!("{e:#}"))),
    }
}

async fn disconnect<S: SocialHost>(
    State(st): St<S>,
    Path(p): Path<String>,
    headers: HeaderMap,
) -> ApiResult<Response> {
    let s = social(&*st)?;
    let p = platform(&p)?;
    s.disconnect(p)
        .map_err(|e| ApiError(StatusCode::INTERNAL_SERVER_ERROR, format!("{e:#}")))?;
    Ok(if wants_html(&headers) {
        Redirect::to("/api/social/page").into_response()
    } else {
        Json(json!({"ok": true})).into_response()
    })
}

#[derive(Deserialize)]
struct CallbackQ {
    code: Option<String>,
    state: Option<String>,
    error: Option<String>,
    error_description: Option<String>,
}

/// Public: the provider sends the browser back here. Only a `state` we handed out works.
async fn callback<S: SocialHost>(
    State(st): St<S>,
    Path(p): Path<String>,
    Query(q): Query<CallbackQ>,
) -> Response {
    let Some(s) = st.social().cloned() else {
        return page_msg(StatusCode::NOT_FOUND, "Sosyal istatistikler kapalı.");
    };
    let Some(p) = Platform::parse(&p) else {
        return page_msg(StatusCode::NOT_FOUND, "Bilinmeyen platform.");
    };
    if let Some(e) = q.error {
        let d = q.error_description.unwrap_or_default();
        return page_msg(
            StatusCode::BAD_REQUEST,
            &format!("{} bağlanmadı: {e} {d}", p.label()),
        );
    }
    let (Some(code), Some(state)) = (q.code, q.state) else {
        return page_msg(StatusCode::BAD_REQUEST, "Eksik yanıt (code/state yok).");
    };
    let res = tokio::task::spawn_blocking(move || s.finish(p, &state, &code)).await;
    match res {
        Ok(Ok(name)) => page_msg(
            StatusCode::OK,
            &format!(
                "✓ {} bağlandı ({name}). Veriler birkaç saniye içinde notlara yazılacak.",
                p.label()
            ),
        ),
        Ok(Err(e)) => page_msg(
            StatusCode::BAD_REQUEST,
            &format!("{} bağlanmadı: {e:#}", p.label()),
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
<title>MindCrab · Sosyal</title><style>{STYLE}</style><body>{body}</body></html>"
    )
}

fn page_msg(code: StatusCode, msg: &str) -> Response {
    let cls = if code.is_success() { "ok" } else { "err" };
    let body = format!(
        "<h1>Sosyal istatistikler</h1><div class=\"card {cls}\">{}</div><p><a class=\"btn\" href=\"/api/social/page\">Bağlantılar</a> <a class=\"btn\" href=\"/\">MindCrab'e dön</a></p>",
        esc(msg)
    );
    (code, Html(shell(&body))).into_response()
}

async fn page<S: SocialHost>(State(st): St<S>) -> Response {
    let Some(s) = st.social().cloned() else {
        return page_msg(
            StatusCode::OK,
            "Kapalı: en az bir platformun anahtarlarını ortam değişkenlerine ekleyip MindCrab'i yeniden başlat (docs/sosyal.md).",
        );
    };
    let v = s.status_json();
    let mut body = format!(
        "<h1>Sosyal istatistikler</h1><p class=\"muted\">Her {} dakikada bir <b>{}/</b> klasörüne yazılır.</p>\
<form method=\"post\" action=\"/api/social/refresh\"><button class=\"primary\">Şimdi güncelle</button></form>",
        v["interval_minutes"],
        esc(v["dir"].as_str().unwrap_or(""))
    );
    for p in Platform::ALL {
        let x = &v["platforms"][p.key()];
        let mut card = format!("<div class=\"card\"><b>{}</b> ", p.label());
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
                "<p><form method=\"post\" action=\"/api/social/{0}/disconnect\"><button>Bağlantıyı kes</button></form> ",
                p.key()
            ));
            if x["can_connect"].as_bool().unwrap_or(false) {
                card.push_str(&format!(
                    "<a class=\"btn\" href=\"/api/social/{}/connect\">Yeniden bağla</a>",
                    p.key()
                ));
            }
            card.push_str("</p>");
        } else if x["can_connect"].as_bool().unwrap_or(false) {
            card.push_str(&format!(
                "<span class=\"muted\">bağlı değil</span><p><a class=\"btn primary\" href=\"/api/social/{}/connect\">Bağla</a></p>",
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
        assert_eq!(esc("<a\"&>"), "&lt;a&quot;&amp;&gt;");
    }
}
