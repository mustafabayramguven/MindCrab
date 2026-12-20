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
}

impl Platform {
    pub const ALL: [Platform; 3] = [Platform::YouTube, Platform::Instagram, Platform::TikTok];

    pub fn parse(s: &str) -> Option<Platform> {
        match s.to_ascii_lowercase().as_str() {
            "youtube" | "yt" => Some(Platform::YouTube),
            "instagram" | "ig" => Some(Platform::Instagram),
            "tiktok" | "tt" => Some(Platform::TikTok),
            _ => None,
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            Platform::YouTube => "youtube",
            Platform::Instagram => "instagram",
            Platform::TikTok => "tiktok",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Platform::YouTube => "YouTube",
            Platform::Instagram => "Instagram",
            Platform::TikTok => "TikTok",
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
    /// A long-lived Instagram token pasted from the Meta dashboard (no OAuth round trip).
    pub instagram_token: Option<String>,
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
        }
    }

    pub fn creds(&self, p: Platform) -> Option<&Creds> {
        match p {
            Platform::YouTube => self.youtube.as_ref(),
            Platform::Instagram => self.instagram.as_ref(),
            Platform::TikTok => self.tiktok.as_ref(),
        }
    }

    /// A platform is usable with app credentials, or (Instagram) a pasted token.
    pub fn configured(&self, p: Platform) -> bool {
        self.creds(p).is_some() || (p == Platform::Instagram && self.instagram_token.is_some())
    }

    pub fn any(&self) -> bool {
        Platform::ALL.iter().any(|p| self.configured(*p))
    }
}

// ------------------------------------------------------------------ data

#[derive(Debug, Clone, Default)]
pub struct Account {
    pub name: String,
    pub url: String,
    pub followers: Option<u64>,
    pub following: Option<u64>,
    pub total_views: Option<u64>,
    pub total_likes: Option<u64>,
    pub items: Option<u64>,
}

#[derive(Debug, Clone, Default)]
pub struct Video {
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
}

#[derive(Debug, Clone)]
pub struct Snapshot {
    pub platform: Platform,
    pub account: Account,
    pub videos: Vec<Video>,
    /// Non-fatal problems (a metric the token can't read, …).
    pub notes: Vec<String>,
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

struct Pending {
    state: String,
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
        if let Some(t) = &cfg.instagram_token
            && tokens.get(Platform::Instagram).is_none()
        {
            tokens.put(Platform::Instagram, Token::long_lived(t.clone(), None))?;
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
        let mut woke = lock.lock().unwrap();
        if !*woke {
            woke = cv.wait_timeout(woke, d).unwrap().0;
        }
        *woke = false;
    }

    /// Asks the worker for a run now.
    pub fn trigger(&self) {
        let (lock, cv) = &self.wake;
        *lock.lock().unwrap() = true;
        cv.notify_all();
    }

    pub fn connected(&self, p: Platform) -> bool {
        self.tokens.get(p).is_some()
    }

    pub fn status_json(&self) -> serde_json::Value {
        let st = self.status.lock().unwrap();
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
        let _g = self.running.lock().unwrap();
        let mut snaps = Vec::new();
        for p in Platform::ALL {
            if !self.cfg.configured(p) || !self.connected(p) {
                continue;
            }
            let started = now_stamp();
            let res = self.fetch(p);
            let mut st = self.status.lock().unwrap();
            let s = st.entry(p).or_default();
            s.last_run = Some(started.clone());
            match res {
                Ok(snap) => {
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
            let mut st = self.status.lock().unwrap();
            for s in &snaps {
                st.entry(s.platform).or_default().error = Some(format!("notes not written: {e:#}"));
            }
        }
    }

    fn fetch(&self, p: Platform) -> Result<Snapshot> {
        let token = self.fresh_token(p)?;
        let max = self.cfg.max_items;
        match p {
            Platform::YouTube => youtube::fetch(&self.http, &token.access, max),
            Platform::Instagram => instagram::fetch(&self.http, &token.access, max),
            Platform::TikTok => tiktok::fetch(&self.http, &token.access, max),
        }
    }

    /// The stored token, refreshed first when it is (about to be) stale.
    fn fresh_token(&self, p: Platform) -> Result<Token> {
        let tok = self
            .tokens
            .get(p)
            .ok_or_else(|| anyhow!("{} is not connected", p.label()))?;
        let now = chrono::Utc::now().timestamp();
        let refreshed = match p {
            Platform::YouTube | Platform::TikTok => {
                if tok.expires_at.is_some_and(|e| e - 300 > now) {
                    return Ok(tok);
                }
                let creds = self
                    .cfg
                    .creds(p)
                    .ok_or_else(|| anyhow!("set the {} client id and secret", p.label()))?;
                let Some(rt) = tok.refresh.clone() else {
                    bail!("{} token expired; connect again", p.label());
                };
                if p == Platform::YouTube {
                    youtube::refresh(&self.http, creds, &rt)?
                } else {
                    tiktok::refresh(&self.http, creds, &rt)?
                }
            }
            Platform::Instagram => {
                // Long-lived tokens last 60 days and can be refreshed once a day old.
                if now - tok.obtained_at < 7 * 86400 {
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
        self.tokens.put(p, t.clone())?;
        Ok(t)
    }

    // -------------------------------------------------------------- OAuth

    /// The provider's consent URL for `p`; `base` is this server's public URL.
    pub fn authorize_url(&self, p: Platform, base: &str) -> Result<String> {
        let creds = self.cfg.creds(p).ok_or_else(|| {
            anyhow!(
                "{} app credentials are not set (see docs/tidecrab.md)",
                p.label()
            )
        })?;
        let base = self.cfg.public_url.as_deref().unwrap_or(base);
        let redirect = format!("{}/callback/{}", base.trim_end_matches('/'), p.key());
        let mut buf = [0u8; 18];
        getrandom::fill(&mut buf).map_err(|e| anyhow!("random: {e}"))?;
        let state = hex::encode(buf);
        let url = match p {
            Platform::YouTube => youtube::authorize_url(creds, &redirect, &state),
            Platform::Instagram => instagram::authorize_url(creds, &redirect, &state),
            Platform::TikTok => tiktok::authorize_url(creds, &redirect, &state),
        };
        let mut pend = self.pending.lock().unwrap();
        pend.retain(|x| x.at.elapsed() < STATE_TTL);
        if pend.len() >= 20 {
            pend.remove(0);
        }
        pend.push(Pending {
            state,
            platform: p,
            redirect,
            at: Instant::now(),
        });
        Ok(url)
    }

    /// Finishes an OAuth round trip: checks `state`, trades `code` for tokens and saves them.
    pub fn finish(&self, p: Platform, state: &str, code: &str) -> Result<String> {
        let pending = {
            let mut pend = self.pending.lock().unwrap();
            pend.retain(|x| x.at.elapsed() < STATE_TTL);
            let i = pend
                .iter()
                .position(|x| {
                    x.platform == p
                        && bool::from(subtle::ConstantTimeEq::ct_eq(
                            x.state.as_bytes(),
                            state.as_bytes(),
                        ))
                })
                .ok_or_else(|| anyhow!("unknown or expired login; start again from TideCrab"))?;
            pend.remove(i)
        };
        let creds = self
            .cfg
            .creds(p)
            .ok_or_else(|| anyhow!("{} app credentials are not set", p.label()))?;
        let tok = match p {
            Platform::YouTube => youtube::exchange(&self.http, creds, code, &pending.redirect)?,
            Platform::Instagram => instagram::exchange(&self.http, creds, code, &pending.redirect)?,
            Platform::TikTok => tiktok::exchange(&self.http, creds, code, &pending.redirect)?,
        };
        let name = tok.account.clone().unwrap_or_else(|| p.label().into());
        self.tokens.put(p, tok)?;
        self.status.lock().unwrap().remove(&p);
        self.trigger();
        Ok(name)
    }

    pub fn disconnect(&self, p: Platform) -> Result<()> {
        self.tokens.remove(p)?;
        self.status.lock().unwrap().remove(&p);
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

#[cfg(test)]
mod tests {
    use super::*;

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
        assert_eq!(Platform::parse("x"), None);
    }
}
