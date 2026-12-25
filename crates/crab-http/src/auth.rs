use crate::BaseState;
use crate::error::ApiError;
use crate::sessions::SESSION_SECS;
use axum::Json;
use axum::extract::{ConnectInfo, Request, State};
use axum::http::{Extensions, HeaderMap, HeaderValue, Method, StatusCode, header};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use axum_extra::extract::cookie::{Cookie, CookieJar, SameSite};
use serde::Deserialize;
use serde_json::json;
use std::collections::HashMap;
use std::hash::BuildHasher;
use std::net::{IpAddr, SocketAddr};
use std::sync::{Arc, LazyLock, Mutex};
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

/// A state-changing request another website (a sibling subdomain included) made the
/// browser send. `SameSite=Strict` cookies still travel between subdomains of one site.
pub fn cross_site(method: &Method, headers: &HeaderMap) -> bool {
    if matches!(*method, Method::GET | Method::HEAD | Method::OPTIONS) {
        return false;
    }
    if let Some(site) = headers.get("sec-fetch-site") {
        return site == "same-site" || site == "cross-site";
    }
    // Browsers leave it out over plain http; then the page's own address must be ours.
    let Some(origin) = headers.get("origin") else {
        return false; // not a browser
    };
    let page = origin
        .to_str()
        .ok()
        .and_then(|o| o.split_once("://"))
        .map(|(_, host)| host);
    let ours = |name: &str| {
        headers
            .get(name)
            .and_then(|v| v.to_str().ok())
            .zip(page)
            .is_some_and(|(h, p)| h.trim().eq_ignore_ascii_case(p))
    };
    !(ours("host") || ours("x-forwarded-host"))
}

/// Refusal for [`cross_site`] requests.
pub fn cross_site_denied() -> Response {
    ApiError(StatusCode::FORBIDDEN, "request from another site".into()).into_response()
}

/// The login cookie should be `Secure`: set so, or the browser came over HTTPS.
pub fn secure_cookie(configured: bool, headers: &HeaderMap) -> bool {
    configured
        || headers
            .get("x-forwarded-proto")
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.split(',').next())
            .is_some_and(|p| p.trim().eq_ignore_ascii_case("https"))
}

fn session_cookie(st: &BaseState, headers: &HeaderMap) -> Result<Cookie<'static>, ApiError> {
    let id = st.sessions.create().map_err(|e| {
        tracing::error!("saving the login session: {e:#}");
        ApiError(
            StatusCode::INTERNAL_SERVER_ERROR,
            "could not save the login session".into(),
        )
    })?;
    Ok(Cookie::build((COOKIE, id))
        .http_only(true)
        .same_site(SameSite::Strict)
        .secure(secure_cookie(st.cfg.cookie_secure, headers))
        .path("/")
        .max_age(time::Duration::seconds(SESSION_SECS))
        .build())
}

pub async fn require_auth(
    State(st): State<Arc<BaseState>>,
    jar: CookieJar,
    req: Request,
    next: Next,
) -> Response {
    let login_required =
        || ApiError(StatusCode::UNAUTHORIZED, "login required".into()).into_response();
    let header = bearer(req.headers()).map(str::to_string);
    let cookie = jar.get(COOKIE).map(|c| c.value().to_string());
    if header.is_none() && cookie.is_none() {
        return login_required();
    }
    // A bearer header or cookie is a guess at the web token like a login is, so it is
    // throttled the same way — and refused unchecked while the client is locked out.
    let who = client_key(req.extensions(), req.headers());
    if let Err(wait) = st.login_limit.check(&who) {
        return too_many(wait);
    }
    if header.as_deref().is_some_and(|t| eq(t, &st.cfg.web_token)) {
        return next.run(req).await;
    }
    // Browsers that logged in before sessions existed hold the token itself.
    let old = cookie.as_deref().is_some_and(|t| eq(t, &st.cfg.web_token));
    if !old && !cookie.as_deref().is_some_and(|t| st.sessions.valid(t)) {
        for t in header.iter().chain(&cookie) {
            st.login_limit.fail(&who, t);
        }
        return login_required();
    }
    if cross_site(req.method(), req.headers()) {
        return cross_site_denied();
    }
    // The page asks for its session once per load: swap an old cookie there.
    let swap = (old && req.uri().path().ends_with("/session"))
        .then(|| session_cookie(&st, req.headers()).ok())
        .flatten();
    let res = next.run(req).await;
    match swap {
        Some(c) => (jar.add(c), res).into_response(),
        None => res,
    }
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
    if cross_site(&Method::POST, &headers) {
        return cross_site_denied();
    }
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
    match session_cookie(&st, &headers) {
        Ok(c) => (jar.add(c), Json(json!({"ok": true}))).into_response(),
        Err(e) => e.into_response(),
    }
}

/// Ends the session on the server too, so a copied cookie stops working.
pub async fn logout(
    State(st): State<Arc<BaseState>>,
    headers: HeaderMap,
    jar: CookieJar,
) -> Response {
    if cross_site(&Method::POST, &headers) {
        return cross_site_denied();
    }
    if let Some(c) = jar.get(COOKIE)
        && let Err(e) = st.sessions.revoke(c.value())
    {
        tracing::error!("ending the login session: {e:#}");
        return ApiError(
            StatusCode::INTERNAL_SERVER_ERROR,
            "could not end the login session".into(),
        )
        .into_response();
    }
    (
        jar.remove(Cookie::build(COOKIE).path("/")),
        Json(json!({"ok": true})),
    )
        .into_response()
}

/// Peers whose `X-Forwarded-For` is believed.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Proxies {
    /// Any loopback or private address: a reverse proxy on this machine, in Docker or
    /// on the home network. The default.
    Private,
    /// Only these networks (address, prefix length); empty = nobody.
    Only(Vec<(IpAddr, u8)>),
}

impl Proxies {
    /// `private`, `none`, or a comma-separated list of addresses and CIDR ranges.
    /// Entries that make no sense are left out: fewer proxies are trusted, not more.
    fn parse(s: &str) -> Proxies {
        match s.trim() {
            "" | "private" => return Proxies::Private,
            "none" => return Proxies::Only(Vec::new()),
            _ => {}
        }
        let mut nets = Vec::new();
        for item in s.split(',').map(str::trim).filter(|i| !i.is_empty()) {
            let (addr, bits) = match item.split_once('/') {
                Some((a, b)) => (a, Some(b)),
                None => (item, None),
            };
            let net = addr.parse::<IpAddr>().ok().and_then(|ip| {
                let max = if ip.is_ipv4() { 32 } else { 128 };
                let bits = match bits {
                    Some(b) => b.parse::<u8>().ok().filter(|b| *b <= max)?,
                    None => max,
                };
                Some((ip, bits))
            });
            match net {
                Some(n) => nets.push(n),
                None => tracing::error!("trusted proxies: ignoring {item:?}"),
            }
        }
        Proxies::Only(nets)
    }

    fn trusts(&self, ip: IpAddr) -> bool {
        match self {
            Proxies::Private => is_local(ip),
            Proxies::Only(nets) => nets.iter().any(|(net, bits)| match (net, ip) {
                (IpAddr::V4(n), IpAddr::V4(i)) => {
                    let mask = u32::MAX.checked_shl(32 - u32::from(*bits)).unwrap_or(0);
                    u32::from(*n) & mask == u32::from(i) & mask
                }
                (IpAddr::V6(n), IpAddr::V6(i)) => {
                    let mask = u128::MAX.checked_shl(128 - u32::from(*bits)).unwrap_or(0);
                    u128::from(*n) & mask == u128::from(i) & mask
                }
                _ => false,
            }),
        }
    }
}

static PROXIES: LazyLock<Proxies> = LazyLock::new(|| {
    let v = ["CRAB_TRUSTED_PROXIES", "MINDCRAB_TRUSTED_PROXIES"]
        .iter()
        .find_map(|n| std::env::var(n).ok())
        .unwrap_or_default();
    Proxies::parse(&v)
});

/// Rate-limit key for a client: its IP address (IPv6 by /64). When the peer is a trusted
/// reverse proxy (`MINDCRAB_TRUSTED_PROXIES`; by default any loopback/private address),
/// the last `X-Forwarded-For` hop names the client instead.
pub fn client_key(ext: &Extensions, headers: &HeaderMap) -> String {
    client_key_via(&PROXIES, ext, headers)
}

fn client_key_via(proxies: &Proxies, ext: &Extensions, headers: &HeaderMap) -> String {
    let Some(ConnectInfo(peer)) = ext.get::<ConnectInfo<SocketAddr>>() else {
        return "-".into();
    };
    let mut ip = canonical_ip(peer.ip());
    if proxies.trusts(ip)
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

    pub fn check(&self, key: &str) -> Result<(), Duration> {
        let map = self.clients.lock().unwrap_or_else(|e| e.into_inner());
        let now = Instant::now();
        match map.get(key).and_then(|s| s.until) {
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
            // Still full: the longest-quiet client makes room (locked-out ones last), so
            // a flood of addresses can't put everyone else into one shared bucket.
            if map.len() >= MAX_CLIENTS
                && let Some(old) = map
                    .iter()
                    .min_by_key(|(_, s)| (s.until.is_some_and(|u| u > now), s.last))
                    .map(|(k, _)| k.clone())
            {
                map.remove(&old);
            }
        }
        let s = map.entry(key.to_string()).or_insert(Strikes {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn limiter_locks_out_after_free_attempts() {
        let l = Limiter::new();
        for i in 0..FREE_FAILS - 1 {
            assert!(l.check("1.2.3.4").is_ok());
            l.fail("1.2.3.4", &format!("guess{i}"));
        }
        // The same wrong credential again (stale cookie) does not count.
        l.fail("1.2.3.4", "guess0");
        assert!(l.check("1.2.3.4").is_ok());
        l.fail("1.2.3.4", "another");
        assert!(l.check("1.2.3.4").is_err());
        assert!(l.check("5.6.7.8").is_ok(), "other clients are not affected");
        l.clear("1.2.3.4");
        assert!(l.check("1.2.3.4").is_ok());
    }

    #[test]
    fn a_flood_of_clients_locks_out_nobody_else() {
        let l = Limiter::new();
        for i in 0..FREE_FAILS {
            l.fail("guesser", &format!("g{i}"));
        }
        for i in 0..MAX_CLIENTS + 50 {
            l.fail(&format!("c{i}"), "x");
        }
        assert!(l.clients.lock().unwrap().len() <= MAX_CLIENTS);
        assert!(l.check("guesser").is_err(), "a locked client stays locked");
        for i in 0..FREE_FAILS {
            l.fail("new", &format!("g{i}"));
        }
        assert!(l.check("new").is_err() && l.check("newer").is_ok());
    }

    #[test]
    fn client_keys() {
        let ext = |addr: &str| {
            let mut e = Extensions::new();
            e.insert(ConnectInfo(addr.parse::<SocketAddr>().unwrap()));
            e
        };
        let mut fwd = HeaderMap::new();
        fwd.insert(
            "x-forwarded-for",
            HeaderValue::from_static("6.6.6.6, 9.8.7.6"),
        );
        assert_eq!(client_key(&ext("127.0.0.1:1"), &fwd), "9.8.7.6");
        assert_eq!(client_key(&ext("172.18.0.2:1"), &fwd), "9.8.7.6");
        // A public peer cannot pick its own key.
        assert_eq!(client_key(&ext("1.2.3.4:1"), &fwd), "1.2.3.4");
        let none = HeaderMap::new();
        assert_eq!(
            client_key(&ext("[2001:db8:1:2:3::4]:1"), &none),
            "2001:db8:1:2::/64"
        );
        assert_eq!(client_key(&ext("[::ffff:1.2.3.4]:1"), &none), "1.2.3.4");
        assert_eq!(client_key(&Extensions::new(), &none), "-");
        // Named proxies only.
        let p = Proxies::parse("172.18.0.0/16, 10.0.0.5, nonsense, 1.2.3.4/99");
        assert_eq!(client_key_via(&p, &ext("172.18.9.2:1"), &fwd), "9.8.7.6");
        assert_eq!(client_key_via(&p, &ext("10.0.0.5:1"), &fwd), "9.8.7.6");
        assert_eq!(client_key_via(&p, &ext("10.0.0.6:1"), &fwd), "10.0.0.6");
        assert_eq!(client_key_via(&p, &ext("1.2.3.4:1"), &fwd), "1.2.3.4");
        let p = Proxies::parse("none");
        assert_eq!(client_key_via(&p, &ext("127.0.0.1:1"), &fwd), "127.0.0.1");
        assert!(Proxies::parse("0.0.0.0/0").trusts("8.8.8.8".parse().unwrap()));
        assert!(Proxies::parse("fd00::/8").trusts("fd12::1".parse().unwrap()));
        assert_eq!(Proxies::parse(" private "), Proxies::Private);
    }

    #[test]
    fn other_sites_cannot_change_anything() {
        let h = |v: &'static str| {
            let mut h = HeaderMap::new();
            h.insert("sec-fetch-site", HeaderValue::from_static(v));
            h
        };
        assert!(cross_site(&Method::POST, &h("same-site")));
        assert!(cross_site(&Method::DELETE, &h("cross-site")));
        assert!(!cross_site(&Method::POST, &h("same-origin")));
        assert!(!cross_site(&Method::GET, &h("cross-site")));
        // Apps and old browsers don't send the header.
        assert!(!cross_site(&Method::POST, &HeaderMap::new()));
        // Plain http: no sec-fetch-site, only the page's address.
        let from = |origin: &str| {
            let mut m = HeaderMap::new();
            m.insert("host", "10.0.0.5:3436".parse().unwrap());
            m.insert("origin", origin.parse().unwrap());
            m
        };
        assert!(!cross_site(&Method::POST, &from("http://10.0.0.5:3436")));
        for other in ["http://10.0.0.5:8080", "https://example.org", "null"] {
            assert!(cross_site(&Method::POST, &from(other)), "{other}");
        }
    }
}
