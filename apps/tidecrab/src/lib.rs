//! TideCrab: pulls channel and video numbers from the official YouTube, Instagram
//! and TikTok APIs on a schedule and writes them into MindCrab smart tables
//! (`Sosyal/Videolar.md`, `Sosyal/Hesaplar.md`, `Sosyal/Geçmiş.md` by default).
//!
//! A separate, optional app: it writes to a MindCrab server through MindCrab's MCP
//! endpoint with a connection key (see [`sink::MindCrab`]), or into a vault folder.
//! Everything runs on one small background thread with the blocking `ureq` client.
//! Credentials come from the environment; OAuth tokens live in
//! `<data>/social_tokens.json` (mode 0600), never in notes.

mod http;
mod instagram;
mod sheet;
mod tiktok;
mod tiktok_business;

/// The platform refused the token or scope (no point asking for more).
fn denied(e: &anyhow::Error) -> bool {
    let s = format!("{e:#}");
    s.contains("HTTP 401") || s.contains("HTTP 403")
}
mod tokens;
mod youtube;

pub mod sink;
pub mod web;

use anyhow::{Result, anyhow, bail};
use serde::Serialize;
use sink::Sink;
use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

pub use tokens::Token;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Platform {
    YouTube,
    Instagram,
    TikTok,
    /// TikTok through the API for Business (Accounts API): watch time, retention,
    /// traffic sources and audience on top of the public counts.
    #[serde(rename = "tiktok-business")]
    TikTokBusiness,
}

impl Platform {
    pub const ALL: [Platform; 4] = [
        Platform::YouTube,
        Platform::Instagram,
        Platform::TikTok,
        Platform::TikTokBusiness,
    ];

    pub fn parse(s: &str) -> Option<Platform> {
        match s.to_ascii_lowercase().as_str() {
            "youtube" | "yt" => Some(Platform::YouTube),
            "instagram" | "ig" => Some(Platform::Instagram),
            "tiktok" | "tt" => Some(Platform::TikTok),
            "tiktok-business" | "ttb" => Some(Platform::TikTokBusiness),
            _ => None,
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            Platform::YouTube => "youtube",
            Platform::Instagram => "instagram",
            Platform::TikTok => "tiktok",
            Platform::TikTokBusiness => "tiktok-business",
        }
    }

    /// The platform as it appears in the notes (both TikTok APIs are "TikTok").
    pub fn label(self) -> &'static str {
        match self {
            Platform::YouTube => "YouTube",
            Platform::Instagram => "Instagram",
            Platform::TikTok | Platform::TikTokBusiness => "TikTok",
        }
    }

    /// The connection's name on TideCrab's own page.
    pub fn name(self) -> &'static str {
        match self {
            Platform::TikTokBusiness => "TikTok İşletme",
            p => p.label(),
        }
    }
}

/// An app's client id and secret (Google OAuth client, Instagram app, TikTok client key).
#[derive(Debug, Clone)]
pub struct Creds {
    pub id: String,
    pub secret: String,
}

#[derive(Debug, Clone)]
pub struct Config {
    /// Vault folder the notes go to.
    pub dir: String,
    pub interval: Duration,
    /// Most recent videos/posts fetched per platform.
    pub max_items: usize,
    /// Public base URL of this server (for OAuth redirects), e.g. https://notes.example.com
    pub public_url: Option<String>,
    pub youtube: Option<Creds>,
    pub instagram: Option<Creds>,
    pub tiktok: Option<Creds>,
    /// A long-lived Instagram token pasted from the Meta dashboard (no OAuth round trip):
    /// `IGAA...` (Instagram Login) or `EAA...` (Facebook Login, system user).
    pub instagram_token: Option<String>,
    /// Instagram account id to read with a Facebook Login token (else found from its pages).
    pub instagram_user: Option<u64>,
    /// TikTok API for Business app id and secret (Accounts API).
    pub tiktok_business: Option<Creds>,
    /// The app's "TikTok account holder authorization URL" from the TikTok for Business portal.
    pub tiktok_business_auth: Option<String>,
    /// Ask YouTube for revenue too (needs a monetized channel).
    pub youtube_revenue: bool,
    /// Newest videos per platform that get an audience retention curve.
    pub retention_videos: usize,
}

fn env(name: &str) -> Option<String> {
    std::env::var(name)
        .ok()
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())
}

fn creds(id: &str, secret: &str) -> Option<Creds> {
    Some(Creds {
        id: env(id)?,
        secret: env(secret)?,
    })
}

impl Config {
    pub fn from_env() -> Config {
        let minutes = env("TIDECRAB_INTERVAL")
            .and_then(|v| v.parse::<u64>().ok())
            .unwrap_or(360)
            .clamp(15, 7 * 24 * 60);
        Config {
            dir: env("TIDECRAB_DIR")
                .unwrap_or_else(|| "Sosyal".into())
                .trim_matches('/')
                .to_string(),
            interval: Duration::from_secs(minutes * 60),
            max_items: env("TIDECRAB_MAX_ITEMS")
                .and_then(|v| v.parse().ok())
                .unwrap_or(200usize)
                .clamp(1, 1000),
            public_url: env("TIDECRAB_PUBLIC_URL").map(|u| u.trim_end_matches('/').to_string()),
            youtube: creds("TIDECRAB_YT_CLIENT_ID", "TIDECRAB_YT_CLIENT_SECRET"),
            instagram: creds("TIDECRAB_IG_APP_ID", "TIDECRAB_IG_APP_SECRET"),
            tiktok: creds(
                "TIDECRAB_TIKTOK_CLIENT_KEY",
                "TIDECRAB_TIKTOK_CLIENT_SECRET",
            ),
            instagram_token: env("TIDECRAB_IG_TOKEN"),
            instagram_user: env("TIDECRAB_IG_USER_ID").and_then(|v| v.trim().parse().ok()),
            tiktok_business: creds("TIDECRAB_TTB_APP_ID", "TIDECRAB_TTB_SECRET"),
            tiktok_business_auth: env("TIDECRAB_TTB_AUTH_URL"),
            youtube_revenue: env("TIDECRAB_YT_REVENUE")
                .is_some_and(|v| matches!(v.as_str(), "1" | "true" | "yes" | "evet")),
            retention_videos: env("TIDECRAB_RETENTION_VIDEOS")
                .and_then(|v| v.parse().ok())
                .unwrap_or(20usize)
                .min(200),
        }
    }

    pub fn creds(&self, p: Platform) -> Option<&Creds> {
        match p {
            Platform::YouTube => self.youtube.as_ref(),
            Platform::Instagram => self.instagram.as_ref(),
            Platform::TikTok => self.tiktok.as_ref(),
            Platform::TikTokBusiness => self
                .tiktok_business
                .as_ref()
                .filter(|_| self.tiktok_business_auth.is_some()),
        }
    }

    /// A platform is usable with app credentials, or (Instagram) a pasted token.
    pub fn configured(&self, p: Platform) -> bool {
        self.creds(p).is_some() || (p == Platform::Instagram && self.instagram_token.is_some())
    }

    fn options(&self) -> Options {
        Options {
            max: self.max_items,
            retention: self.retention_videos,
            revenue: self.youtube_revenue,
            ig_user: self.instagram_user,
        }
    }

    pub fn any(&self) -> bool {
        Platform::ALL.iter().any(|p| self.configured(*p))
    }
}

// ------------------------------------------------------------------ data

/// What a fetch asks for.
#[derive(Debug, Clone, Copy)]
pub struct Options {
    /// Most recent videos/posts.
    pub max: usize,
    /// Newest videos that get a retention curve.
    pub retention: usize,
    /// YouTube revenue (monetized channels only).
    pub revenue: bool,
    /// Instagram account to read with a Facebook Login token.
    pub ig_user: Option<u64>,
}

#[derive(Debug, Clone, Default)]
pub struct Account {
    pub name: String,
    pub url: String,
    pub followers: Option<u64>,
    pub following: Option<u64>,
    pub total_views: Option<u64>,
    pub total_likes: Option<u64>,
    pub items: Option<u64>,
    /// Totals over the last 28 days.
    pub recent: Recent,
}

/// Account totals over the last 28 days (what the Studio / Insights overview shows).
#[derive(Debug, Clone, Default)]
pub struct Recent {
    pub views: Option<u64>,
    pub minutes: Option<f64>,
    pub new_followers: Option<u64>,
    pub lost_followers: Option<u64>,
    pub profile_views: Option<u64>,
    pub reach: Option<u64>,
    pub engaged: Option<u64>,
    pub interactions: Option<u64>,
    pub website_clicks: Option<u64>,
    pub revenue: Option<f64>,
}

#[derive(Debug, Clone, Default)]
pub struct Video {
    /// The platform's own id (not written to notes).
    pub id: String,
    pub title: String,
    pub url: String,
    /// YYYY-MM-DD
    pub date: String,
    pub kind: String,
    pub duration_s: Option<f64>,
    pub views: Option<u64>,
    pub likes: Option<u64>,
    pub comments: Option<u64>,
    pub shares: Option<u64>,
    pub saves: Option<u64>,
    pub reach: Option<u64>,
    pub avg_watch_s: Option<f64>,
    /// Total watch time in minutes.
    pub minutes: Option<f64>,
    /// Average share of the video watched, in percent.
    pub view_pct: Option<f64>,
    /// Viewers who watched to the end, in percent.
    pub full_pct: Option<f64>,
    /// Views skipped in the first seconds, in percent (Instagram Reels).
    pub skip_pct: Option<f64>,
    pub new_followers: Option<u64>,
    pub lost_followers: Option<u64>,
    pub profile_visits: Option<u64>,
    pub interactions: Option<u64>,
    pub dislikes: Option<u64>,
    pub playlist_adds: Option<u64>,
    pub revenue: Option<f64>,
}

/// Which note a breakdown row goes to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Table {
    /// Who watches: age, gender, country, city, device, subscribed or not.
    Audience,
    /// Where views come from: traffic source, playback location, share target.
    Traffic,
}

/// One slice of a breakdown, e.g. Audience / "Yaş" / "18-24" / 41 %.
#[derive(Debug, Clone, Default)]
pub struct Slice {
    pub kind: String,
    pub value: String,
    /// Percent of the whole.
    pub share: Option<f64>,
    pub views: Option<u64>,
    pub minutes: Option<f64>,
    pub count: Option<u64>,
}

#[derive(Debug, Clone, Default)]
pub struct Day {
    /// YYYY-MM-DD
    pub date: String,
    pub views: Option<u64>,
    pub minutes: Option<f64>,
    pub new_followers: Option<u64>,
    pub lost_followers: Option<u64>,
    pub followers: Option<u64>,
    pub profile_views: Option<u64>,
    pub reach: Option<u64>,
    pub likes: Option<u64>,
    pub comments: Option<u64>,
    pub shares: Option<u64>,
    pub revenue: Option<f64>,
}

/// An audience retention curve: share of the starting audience still watching at
/// 10 %, 20 % … 100 % of the video.
#[derive(Debug, Clone, Default)]
pub struct Retention {
    pub title: String,
    pub url: String,
    pub date: String,
    /// Eleven points: 0 %, 10 % … 100 %, as percent of views.
    pub points: Vec<Option<f64>>,
    /// 0–1: how this video holds viewers compared with similar-length videos.
    pub relative: Option<f64>,
}

#[derive(Debug, Clone, Default)]
pub struct Story {
    pub url: String,
    pub date: String,
    pub kind: String,
    pub views: Option<u64>,
    pub reach: Option<u64>,
    pub replies: Option<u64>,
    pub shares: Option<u64>,
    pub interactions: Option<u64>,
    pub follows: Option<u64>,
    pub profile_visits: Option<u64>,
    pub tap_forward: Option<u64>,
    pub tap_back: Option<u64>,
    pub tap_exit: Option<u64>,
    pub swipe_forward: Option<u64>,
}

#[derive(Debug, Clone)]
pub struct Snapshot {
    pub platform: Platform,
    pub account: Account,
    pub videos: Vec<Video>,
    pub breakdowns: Vec<(Table, Slice)>,
    pub days: Vec<Day>,
    pub retention: Vec<Retention>,
    pub stories: Vec<Story>,
    /// Non-fatal problems (a metric the token can't read, …).
    pub notes: Vec<String>,
}

impl Snapshot {
    pub fn new(platform: Platform, account: Account) -> Snapshot {
        Snapshot {
            platform,
            account,
            videos: Vec::new(),
            breakdowns: Vec::new(),
            days: Vec::new(),
            retention: Vec::new(),
            stories: Vec::new(),
            notes: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct Status {
    pub last_run: Option<String>,
    pub last_ok: Option<String>,
    pub error: Option<String>,
    pub warnings: Vec<String>,
    pub items: usize,
}

// ------------------------------------------------------------------ service

/// A lock whose data stays usable after a thread panicked while holding it.
fn locked<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|p| p.into_inner())
}

fn random() -> Result<String> {
    let mut buf = [0u8; 32];
    getrandom::fill(&mut buf).map_err(|e| anyhow!("random: {e}"))?;
    Ok(hex::encode(buf))
}

/// Where to send the browser to connect an account.
pub struct Connect {
    pub url: String,
    /// For a cookie: only the browser that has it can finish this login.
    pub nonce: String,
}

/// A login that came back with a `state` and browser cookie we handed out.
pub struct Returned(Pending);

struct Pending {
    state: String,
    nonce: String,
    /// PKCE secret, where the platform's web login takes one (YouTube).
    verifier: String,
    platform: Platform,
    redirect: String,
    at: Instant,
}

pub struct Social {
    pub cfg: Config,
    sink: Arc<dyn Sink>,
    http: http::Http,
    tokens: tokens::Store,
    pending: Mutex<Vec<Pending>>,
    status: Mutex<HashMap<Platform, Status>>,
    /// Set to wake the worker for an immediate run.
    wake: (Mutex<bool>, Condvar),
    /// Serializes runs (worker vs. a refresh from the API).
    running: Mutex<()>,
}

const STATE_TTL: Duration = Duration::from_secs(15 * 60);

fn now_stamp() -> String {
    chrono::Local::now().format("%Y-%m-%d %H:%M").to_string()
}

pub fn today() -> String {
    chrono::Local::now().format("%Y-%m-%d").to_string()
}

impl Social {
    /// `data` holds the OAuth tokens; `sink` is where the notes go.
    pub fn new(sink: Arc<dyn Sink>, data: &Path, cfg: Config) -> Result<Arc<Social>> {
        std::fs::create_dir_all(data)?;
        let tokens = tokens::Store::open(data.join("social_tokens.json"))?;
        if let Some(t) = &cfg.instagram_token {
            // A token pasted into .env wins over the stored one whenever it
            // changes; an unchanged one keeps its refreshed copy.
            let mark = tokens::fingerprint(t);
            match tokens.get(Platform::Instagram) {
                Some(s) if s.source.as_deref() == Some(mark.as_str()) => {}
                // Stored by an older TideCrab from an Instagram Login token in
                // .env and maybe refreshed since: keep it, now marked.
                Some(mut s)
                    if s.source.is_none()
                        && !instagram::is_facebook(t)
                        && !instagram::is_facebook(&s.access) =>
                {
                    s.source = Some(mark);
                    tokens.put(Platform::Instagram, s)?;
                }
                _ => {
                    let mut tok = Token::long_lived(t.clone(), None);
                    tok.source = Some(mark);
                    tokens.put(Platform::Instagram, tok)?;
                }
            }
        }
        Ok(Arc::new(Social {
            cfg,
            sink,
            http: http::Http::new(),
            tokens,
            pending: Mutex::new(Vec::new()),
            status: Mutex::new(HashMap::new()),
            wake: (Mutex::new(false), Condvar::new()),
            running: Mutex::new(()),
        }))
    }

    /// Starts the background worker: a first run shortly after start, then every interval.
    pub fn spawn(self: &Arc<Self>) {
        let me = self.clone();
        std::thread::Builder::new()
            .name("tidecrab".into())
            .stack_size(512 * 1024)
            .spawn(move || {
                me.sleep(Duration::from_secs(20));
                loop {
                    me.run_all();
                    me.sleep(me.cfg.interval);
                }
            })
            .expect("spawn social thread");
        tracing::info!(
            "tidecrab: every {} min into {}/ on {}",
            self.cfg.interval.as_secs() / 60,
            self.cfg.dir,
            self.sink.describe()
        );
    }

    fn sleep(&self, d: Duration) {
        let (lock, cv) = &self.wake;
        let mut woke = locked(lock);
        if !*woke {
            woke = cv
                .wait_timeout(woke, d)
                .unwrap_or_else(|p| p.into_inner())
                .0;
        }
        *woke = false;
    }

    /// Asks the worker for a run now.
    pub fn trigger(&self) {
        let (lock, cv) = &self.wake;
        *locked(lock) = true;
        cv.notify_all();
    }

    pub fn connected(&self, p: Platform) -> bool {
        self.tokens.get(p).is_some()
    }

    pub fn status_json(&self) -> serde_json::Value {
        let st = locked(&self.status);
        let mut out = serde_json::Map::new();
        for p in Platform::ALL {
            let tok = self.tokens.get(p);
            out.insert(
                p.key().into(),
                serde_json::json!({
                    "configured": self.cfg.configured(p),
                    "can_connect": self.cfg.creds(p).is_some(),
                    "connected": tok.is_some(),
                    "account": tok.as_ref().and_then(|t| t.account.clone()),
                    "status": st.get(&p).cloned().unwrap_or_default(),
                }),
            );
        }
        serde_json::json!({
            "target": self.sink.describe(),
            "dir": self.cfg.dir,
            "interval_minutes": self.cfg.interval.as_secs() / 60,
            "platforms": out,
        })
    }

    /// Fetches every connected platform and writes the notes.
    pub fn run_all(&self) {
        let _g = locked(&self.running);
        let mut snaps = Vec::new();
        // Business before the public TikTok API: when it works it gives
        // everything the public one does, and more; when it fails, the public
        // one still runs.
        let order = [
            Platform::YouTube,
            Platform::Instagram,
            Platform::TikTokBusiness,
            Platform::TikTok,
        ];
        let mut business_ok = false;
        for p in order {
            if !self.cfg.configured(p) || !self.connected(p) {
                continue;
            }
            if p == Platform::TikTok && business_ok {
                continue;
            }
            let started = now_stamp();
            let res = self.fetch(p);
            let mut st = locked(&self.status);
            let s = st.entry(p).or_default();
            s.last_run = Some(started.clone());
            match res {
                Ok(snap) => {
                    business_ok |= p == Platform::TikTokBusiness;
                    s.last_ok = Some(started);
                    s.error = None;
                    s.warnings = snap.notes.clone();
                    s.items = snap.videos.len();
                    for n in &snap.notes {
                        tracing::warn!("{}: {n}", p.key());
                    }
                    snaps.push(snap);
                }
                Err(e) => {
                    let msg = format!("{e:#}");
                    tracing::warn!("{}: {msg}", p.key());
                    s.error = Some(msg);
                }
            }
        }
        if snaps.is_empty() {
            return;
        }
        if let Err(e) = sheet::write(self.sink.as_ref(), &self.cfg.dir, &snaps) {
            tracing::warn!(" writing notes failed: {e:#}");
            let mut st = locked(&self.status);
            for s in &snaps {
                st.entry(s.platform).or_default().error = Some(format!("notes not written: {e:#}"));
            }
        }
    }

    fn fetch(&self, p: Platform) -> Result<Snapshot> {
        let token = self.fresh_token(p)?;
        let o = self.cfg.options();
        match p {
            Platform::YouTube => youtube::fetch(&self.http, &token.access, &o),
            Platform::Instagram => instagram::fetch(&self.http, &token.access, &o),
            Platform::TikTok => tiktok::fetch(&self.http, &token.access, o.max),
            Platform::TikTokBusiness => tiktok_business::fetch(
                &self.http,
                &token.access,
                token.user.as_deref().unwrap_or(""),
                &o,
            ),
        }
    }

    /// The stored token, refreshed first when it is (about to be) stale.
    fn fresh_token(&self, p: Platform) -> Result<Token> {
        let tok = self
            .tokens
            .get(p)
            .ok_or_else(|| anyhow!("{} is not connected", p.name()))?;
        let now = chrono::Utc::now().timestamp();
        let refreshed = match p {
            Platform::YouTube | Platform::TikTok | Platform::TikTokBusiness => {
                if tok.expires_at.is_some_and(|e| e - 300 > now) {
                    return Ok(tok);
                }
                let creds = self
                    .cfg
                    .creds(p)
                    .ok_or_else(|| anyhow!("set the {} client id and secret", p.name()))?;
                let Some(rt) = tok.refresh.clone() else {
                    bail!("{} token expired; connect again", p.name());
                };
                match p {
                    Platform::YouTube => youtube::refresh(&self.http, creds, &rt)?,
                    Platform::TikTok => tiktok::refresh(&self.http, creds, &rt)?,
                    _ => tiktok_business::refresh(&self.http, creds, &rt)?,
                }
            }
            Platform::Instagram => {
                // Long-lived tokens last 60 days and can be refreshed once a day old.
                // Facebook Login tokens (system users) don't expire and can't be refreshed.
                if instagram::is_facebook(&tok.access) || now - tok.obtained_at < 7 * 86400 {
                    return Ok(tok);
                }
                match instagram::refresh(&self.http, &tok.access) {
                    Ok(t) => t,
                    Err(e) if tok.expires_at.is_none_or(|x| x > now) => {
                        tracing::warn!("instagram: token refresh failed: {e:#}");
                        return Ok(tok);
                    }
                    Err(e) => return Err(e),
                }
            }
        };
        let mut t = refreshed;
        if t.refresh.is_none() {
            t.refresh = tok.refresh.clone();
        }
        if t.account.is_none() {
            t.account = tok.account.clone();
        }
        if t.user.is_none() {
            t.user = tok.user.clone();
        }
        if t.source.is_none() {
            t.source = tok.source.clone();
        }
        // Disconnected or connected anew meanwhile: don't bring the old account back.
        self.tokens
            .swap(p, &tok.access, t)?
            .ok_or_else(|| anyhow!("{} was disconnected", p.name()))
    }

    // -------------------------------------------------------------- OAuth

    /// The provider's consent URL for `p`; `base` is this server's public URL.
    pub fn authorize_url(&self, p: Platform, base: &str) -> Result<Connect> {
        let creds = self.cfg.creds(p).ok_or_else(|| {
            anyhow!(
                "{} app credentials are not set (see docs/tidecrab.md)",
                p.name()
            )
        })?;
        let base = self.cfg.public_url.as_deref().unwrap_or(base);
        let redirect = format!("{}/callback/{}", base.trim_end_matches('/'), p.key());
        let (state, nonce, verifier) = (random()?, random()?, random()?);
        let url = match p {
            Platform::YouTube => youtube::authorize_url(
                creds,
                &redirect,
                &state,
                &verifier,
                self.cfg.youtube_revenue,
            ),
            Platform::Instagram => instagram::authorize_url(creds, &redirect, &state),
            Platform::TikTok => tiktok::authorize_url(creds, &redirect, &state),
            Platform::TikTokBusiness => tiktok_business::authorize_url(
                self.cfg.tiktok_business_auth.as_deref().unwrap_or(""),
                &redirect,
                &state,
            )?,
        };
        let mut pend = locked(&self.pending);
        pend.retain(|x| x.at.elapsed() < STATE_TTL);
        if pend.len() >= 20 {
            pend.remove(0);
        }
        pend.push(Pending {
            state,
            nonce: nonce.clone(),
            verifier,
            platform: p,
            redirect,
            at: Instant::now(),
        });
        Ok(Connect { url, nonce })
    }

    /// Checks that a callback belongs to a login this browser started (`nonce` is its
    /// cookie). Each works once.
    pub fn returned(&self, p: Platform, state: &str, nonce: &str) -> Result<Returned> {
        let same = |a: &str, b: &str| {
            bool::from(subtle::ConstantTimeEq::ct_eq(a.as_bytes(), b.as_bytes()))
        };
        let mut pend = locked(&self.pending);
        pend.retain(|x| x.at.elapsed() < STATE_TTL);
        let i = pend
            .iter()
            .position(|x| x.platform == p && same(&x.state, state) && same(&x.nonce, nonce))
            .ok_or_else(|| {
                anyhow!(
                    "unknown or expired login; start again from TideCrab, in this browser and at {}",
                    self.cfg.public_url.as_deref().unwrap_or("this address")
                )
            })?;
        Ok(Returned(pend.remove(i)))
    }

    /// Finishes an OAuth round trip: trades `code` for tokens and saves them.
    pub fn finish(&self, Returned(pending): Returned, code: &str) -> Result<String> {
        let p = pending.platform;
        let creds = self
            .cfg
            .creds(p)
            .ok_or_else(|| anyhow!("{} app credentials are not set", p.name()))?;
        let tok = match p {
            Platform::YouTube => youtube::exchange(
                &self.http,
                creds,
                code,
                &pending.redirect,
                &pending.verifier,
            )?,
            Platform::Instagram => instagram::exchange(&self.http, creds, code, &pending.redirect)?,
            Platform::TikTok => tiktok::exchange(&self.http, creds, code, &pending.redirect)?,
            Platform::TikTokBusiness => {
                tiktok_business::exchange(&self.http, creds, code, &pending.redirect)?
            }
        };
        let name = tok.account.clone().unwrap_or_else(|| p.name().into());
        self.tokens.put(p, tok)?;
        locked(&self.status).remove(&p);
        self.trigger();
        Ok(name)
    }

    pub fn disconnect(&self, p: Platform) -> Result<()> {
        self.tokens.remove(p)?;
        locked(&self.status).remove(&p);
        Ok(())
    }
}

/// Short display text for a title/caption: first line, no hashtags or wiki links, max 90 chars.
pub fn clean_title(s: &str) -> String {
    let line = s.lines().find(|l| !l.trim().is_empty()).unwrap_or("");
    let words: Vec<&str> = line
        .split_whitespace()
        .filter(|w| !w.starts_with('#') && !w.starts_with('@'))
        .collect();
    let mut t = words.join(" ").replace("[[", "[ [").replace("]]", "] ]");
    if t.chars().count() > 90 {
        t = t.chars().take(89).collect::<String>() + "…";
    }
    if t.is_empty() {
        "(başlıksız)".into()
    } else {
        t
    }
}

/// Text from a platform (an account or city name) as one short line for a table cell.
pub fn one_line(s: &str) -> String {
    let t = s.split_whitespace().collect::<Vec<_>>().join(" ");
    let t = t.replace("[[", "[ [").replace("]]", "] ]");
    if t.chars().count() > 90 {
        t.chars().take(89).collect::<String>() + "…"
    } else {
        t
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Nowhere;
    impl Sink for Nowhere {
        fn read(&self, _: &str) -> Result<Option<(String, String)>> {
            Ok(None)
        }
        fn write(&self, _: &str, _: &str, _: Option<&str>) -> Result<sink::Written> {
            Ok(sink::Written::Ok)
        }
        fn describe(&self) -> String {
            "nowhere".into()
        }
    }

    #[test]
    fn a_login_only_finishes_in_the_browser_that_started_it() {
        let d = tempfile::tempdir().unwrap();
        let mut cfg = Config::from_env();
        cfg.youtube = Some(Creds {
            id: "id".into(),
            secret: "s".into(),
        });
        let s = Social::new(Arc::new(Nowhere), d.path(), cfg).unwrap();
        let c = s
            .authorize_url(Platform::YouTube, "https://n.example")
            .unwrap();
        let state = c.url.split("&state=").nth(1).unwrap();
        let state = state.split('&').next().unwrap();
        assert!(!c.url.contains(&c.nonce));
        assert!(s.returned(Platform::YouTube, state, "").is_err());
        assert!(s.returned(Platform::YouTube, state, "other").is_err());
        assert!(s.returned(Platform::TikTok, state, &c.nonce).is_err());
        assert!(s.returned(Platform::YouTube, state, &c.nonce).is_ok());
        assert!(s.returned(Platform::YouTube, state, &c.nonce).is_err());
    }

    #[test]
    fn platform_names_stay_one_line() {
        assert_eq!(one_line(" @me \n [[x]] "), "@me [ [x] ]");
        assert_eq!(one_line(&"a".repeat(200)).chars().count(), 90);
    }

    #[test]
    fn titles_are_cleaned() {
        assert_eq!(
            clean_title("SCP-173 heykel #shorts #scp\nikinci satır"),
            "SCP-173 heykel"
        );
        assert_eq!(clean_title("#fyp #keşfet"), "(başlıksız)");
        assert_eq!(clean_title("[[Not]] bak"), "[ [Not] ] bak");
        assert_eq!(clean_title(&"a".repeat(200)).chars().count(), 90);
    }

    #[test]
    fn platforms_parse() {
        assert_eq!(Platform::parse("YT"), Some(Platform::YouTube));
        assert_eq!(Platform::parse("tiktok"), Some(Platform::TikTok));
        assert_eq!(
            Platform::parse("tiktok-business"),
            Some(Platform::TikTokBusiness)
        );
        assert_eq!(Platform::TikTokBusiness.label(), "TikTok");
        assert_eq!(Platform::parse("x"), None);
    }
}
