use crate::BaseState;
use crate::error::ApiError;
use axum::Json;
use axum::extract::{ConnectInfo, Request, State};
use axum::http::{Extensions, HeaderMap, HeaderValue, StatusCode, header};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use axum_extra::extract::cookie::{Cookie, CookieJar, SameSite};
use serde::Deserialize;
use serde_json::json;
use std::collections::HashMap;
use std::hash::BuildHasher;
use std::net::{IpAddr, SocketAddr};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use subtle::ConstantTimeEq;

pub const COOKIE: &str = "mindcrab_session";

pub fn eq(a: &str, b: &str) -> bool {
    a.as_bytes().ct_eq(b.as_bytes()).into()
}

pub fn bearer(headers: &HeaderMap) -> Option<&str> {
    headers
        .get(header::AUTHORIZATION)?
        .to_str()
        .ok()?
        .strip_prefix("Bearer ")
        .map(str::trim)
}

pub async fn require_auth(
    State(st): State<Arc<BaseState>>,
    jar: CookieJar,
    req: Request,
    next: Next,
) -> Response {
    let login_required =
        || ApiError(StatusCode::UNAUTHORIZED, "login required".into()).into_response();
    let presented: Vec<String> = bearer(req.headers())
        .into_iter()
        .chain(jar.get(COOKIE).map(|c| c.value()))
        .map(str::to_string)
        .collect();
    if presented.is_empty() {
        return login_required();
    }
    let who = client_key(req.extensions(), req.headers());
    if let Err(wait) = st.login_limit.check(&who) {
        return too_many(wait);
    }
    if !presented.iter().any(|t| eq(t, &st.cfg.web_token)) {
        for t in &presented {
            st.login_limit.fail(&who, t);
        }
        return login_required();
    }
    next.run(req).await
}

#[derive(Deserialize)]
pub struct LoginReq {
    pub token: String,
}

pub async fn login(
    State(st): State<Arc<BaseState>>,
    ext: Extensions,
    headers: HeaderMap,
    jar: CookieJar,
    Json(r): Json<LoginReq>,
) -> Response {
    let who = client_key(&ext, &headers);
    if let Err(wait) = st.login_limit.check(&who) {
        return too_many(wait);
    }
    let token = r.token.trim();
    if !eq(token, &st.cfg.web_token) {
        st.login_limit.fail(&who, token);
        tokio::time::sleep(Duration::from_millis(800)).await;
        return ApiError(StatusCode::UNAUTHORIZED, "wrong token".into()).into_response();
    }
    st.login_limit.clear(&who);
    let cookie = Cookie::build((COOKIE, st.cfg.web_token.clone()))
        .http_only(true)
        .same_site(SameSite::Strict)
        .secure(st.cfg.cookie_secure)
        .path("/")
        .permanent()
        .build();
    (jar.add(cookie), Json(json!({"ok": true}))).into_response()
}

pub async fn logout(jar: CookieJar) -> Response {
    (
        jar.remove(Cookie::build(COOKIE).path("/")),
        Json(json!({"ok": true})),
    )
        .into_response()
}

/// Rate-limit key for a client: its IP address (IPv6 by /64). When the peer is a
/// reverse proxy on a loopback/private address, the last `X-Forwarded-For` hop
/// names the client instead.
pub fn client_key(ext: &Extensions, headers: &HeaderMap) -> String {
    let Some(ConnectInfo(peer)) = ext.get::<ConnectInfo<SocketAddr>>() else {
        return "-".into();
    };
    let mut ip = canonical_ip(peer.ip());
    if is_local(ip)
        && let Some(fwd) = headers
            .get_all("x-forwarded-for")
            .iter()
            .next_back()
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.rsplit(',').next())
            .and_then(|v| v.trim().parse::<IpAddr>().ok())
    {
        ip = canonical_ip(fwd);
    }
    match ip {
        IpAddr::V4(v4) => v4.to_string(),
        IpAddr::V6(v6) => {
            let s = v6.segments();
            format!("{:x}:{:x}:{:x}:{:x}::/64", s[0], s[1], s[2], s[3])
        }
    }
}

fn canonical_ip(ip: IpAddr) -> IpAddr {
    match ip {
        IpAddr::V6(v6) => v6.to_ipv4_mapped().map_or(ip, IpAddr::V4),
        v4 => v4,
    }
}

fn is_local(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v) => v.is_loopback() || v.is_private() || v.is_link_local(),
        IpAddr::V6(v) => {
            v.is_loopback()
                || (v.segments()[0] & 0xfe00) == 0xfc00
                || (v.segments()[0] & 0xffc0) == 0xfe80
        }
    }
}

pub fn too_many(wait: Duration) -> Response {
    let mut r = ApiError(
        StatusCode::TOO_MANY_REQUESTS,
        "too many failed attempts, try again later".into(),
    )
    .into_response();
    r.headers_mut()
        .insert(header::RETRY_AFTER, HeaderValue::from(wait.as_secs() + 1));
    r
}

const FREE_FAILS: u32 = 5;
const MAX_LOCK: Duration = Duration::from_secs(300);
const FORGET_AFTER: Duration = Duration::from_secs(15 * 60);
const MAX_CLIENTS: usize = 4096;
const OVERFLOW: &str = "*";

/// Per-client failed-authentication throttle with exponential lockout.
pub struct Limiter {
    clients: Mutex<HashMap<String, Strikes>>,
    hasher: std::collections::hash_map::RandomState,
}

struct Strikes {
    fails: u32,
    last: Instant,
    until: Option<Instant>,
    recent: [u64; 4],
}

impl Default for Limiter {
    fn default() -> Self {
        Self::new()
    }
}

impl Limiter {
    pub fn new() -> Self {
        Self {
            clients: Mutex::new(HashMap::new()),
            hasher: Default::default(),
        }
    }

    fn slot<'k>(map: &HashMap<String, Strikes>, key: &'k str) -> &'k str {
        if map.contains_key(key) || map.len() < MAX_CLIENTS {
            key
        } else {
            OVERFLOW
        }
    }

    pub fn check(&self, key: &str) -> Result<(), Duration> {
        let map = self.clients.lock().unwrap_or_else(|e| e.into_inner());
        let now = Instant::now();
        match map.get(Self::slot(&map, key)).and_then(|s| s.until) {
            Some(until) if until > now => Err(until - now),
            _ => Ok(()),
        }
    }

    pub fn fail(&self, key: &str, credential: &str) {
        let hash = self.hasher.hash_one(credential);
        let mut map = self.clients.lock().unwrap_or_else(|e| e.into_inner());
        let now = Instant::now();
        let active = |s: &Strikes| {
            s.until.is_some_and(|u| u > now) || now.duration_since(s.last) < FORGET_AFTER
        };
        if !map.contains_key(key) && map.len() >= MAX_CLIENTS {
            map.retain(|_, s| active(s));
        }
        let slot = Self::slot(&map, key).to_string();
        let s = map.entry(slot).or_insert(Strikes {
            fails: 0,
            last: now,
            until: None,
            recent: [0; 4],
        });
        if !active(s) {
            s.fails = 0;
            s.recent = [0; 4];
        }
        s.last = now;
        if s.recent.contains(&hash) {
            return;
        }
        s.recent.rotate_right(1);
        s.recent[0] = hash;
        s.fails = s.fails.saturating_add(1);
        if s.fails >= FREE_FAILS {
            let lock = Duration::from_secs(1 << (s.fails - FREE_FAILS).min(16));
            s.until = Some(now + lock.min(MAX_LOCK));
        }
    }

    pub fn clear(&self, key: &str) {
        self.clients
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(key);
    }
}

/// SHA-256 hex hash of a token (for storing connection tokens securely).
pub fn token_hash(token: &str) -> String {
    use sha2::{Digest, Sha256};
    hex::encode(Sha256::digest(token.as_bytes()))
}
