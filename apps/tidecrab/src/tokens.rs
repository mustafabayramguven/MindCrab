//! OAuth tokens per platform, kept in one JSON file in the data dir (mode 0600).

use super::Platform;
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Mutex;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Token {
    pub access: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub refresh: Option<String>,
    /// Unix seconds when `access` stops working.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expires_at: Option<i64>,
    /// Unix seconds when the token was issued or last refreshed.
    pub obtained_at: i64,
    /// Display name of the connected account.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub account: Option<String>,
    /// The platform's id for the account when calls need it (TikTok business_id).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub user: Option<String>,
    /// Fingerprint of the .env value this token came from, to notice a new one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
}

/// A short, stable fingerprint of a secret (FNV-1a), never the secret itself.
pub fn fingerprint(secret: &str) -> String {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in secret.bytes() {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    format!("{h:016x}")
}

impl Token {
    pub fn new(access: String, refresh: Option<String>, expires_in: Option<i64>) -> Token {
        let now = chrono::Utc::now().timestamp();
        Token {
            access,
            refresh,
            expires_at: expires_in.map(|s| now + s),
            obtained_at: now,
            account: None,
            user: None,
            source: None,
        }
    }

    pub fn long_lived(access: String, expires_in: Option<i64>) -> Token {
        Token::new(access, None, expires_in)
    }
}

pub struct Store {
    path: PathBuf,
    map: Mutex<HashMap<String, Token>>,
}

impl Store {
    pub fn open(path: PathBuf) -> Result<Store> {
        let map = match std::fs::read_to_string(&path) {
            Ok(s) => {
                serde_json::from_str(&s).with_context(|| format!("reading {}", path.display()))?
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => HashMap::new(),
            Err(e) => return Err(e).with_context(|| format!("reading {}", path.display())),
        };
        Ok(Store {
            path,
            map: Mutex::new(map),
        })
    }

    pub fn get(&self, p: Platform) -> Option<Token> {
        super::locked(&self.map).get(p.key()).cloned()
    }

    pub fn put(&self, p: Platform, t: Token) -> Result<()> {
        let mut m = super::locked(&self.map);
        m.insert(p.key().into(), t);
        self.save(&m)
    }

    /// Saves a refreshed token over the one with `old` access, and returns it. When the
    /// platform was connected anew meanwhile that token is returned instead; `None`
    /// when it was disconnected.
    pub fn swap(&self, p: Platform, old: &str, t: Token) -> Result<Option<Token>> {
        let mut m = super::locked(&self.map);
        match m.get(p.key()) {
            None => Ok(None),
            Some(now) if now.access != old => Ok(Some(now.clone())),
            Some(_) => {
                m.insert(p.key().into(), t.clone());
                self.save(&m)?;
                Ok(Some(t))
            }
        }
    }

    pub fn remove(&self, p: Platform) -> Result<()> {
        let mut m = super::locked(&self.map);
        m.remove(p.key());
        self.save(&m)
    }

    fn save(&self, m: &HashMap<String, Token>) -> Result<()> {
        crab_core::app::write_private(&self.path, &serde_json::to_vec_pretty(m)?)
            .with_context(|| format!("writing {}", self.path.display()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fingerprint_is_stable_and_short() {
        assert_eq!(super::fingerprint(""), "cbf29ce484222325");
        assert_eq!(super::fingerprint("EAAx"), super::fingerprint("EAAx"));
        assert_ne!(super::fingerprint("EAAx"), super::fingerprint("EAAy"));
        assert_eq!(super::fingerprint("EAAx").len(), 16);
    }

    #[test]
    fn round_trips_and_is_private() {
        let d = tempfile::tempdir().unwrap();
        let path = d.path().join("social_tokens.json");
        let s = Store::open(path.clone()).unwrap();
        assert!(s.get(Platform::TikTok).is_none());
        let mut t = Token::new("a".into(), Some("r".into()), Some(3600));
        t.account = Some("@me".into());
        s.put(Platform::TikTok, t).unwrap();
        let s2 = Store::open(path.clone()).unwrap();
        let got = s2.get(Platform::TikTok).unwrap();
        assert_eq!(got.refresh.as_deref(), Some("r"));
        assert_eq!(got.account.as_deref(), Some("@me"));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&path).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o600);
        }
        let new = || Token::new("b".into(), None, None);
        let t = s2.swap(Platform::TikTok, "a", new()).unwrap().unwrap();
        assert_eq!(t.access, "b");
        let t = s2.swap(Platform::TikTok, "a", new()).unwrap().unwrap();
        assert_eq!(t.access, "b", "connected anew: keep that one");
        s2.remove(Platform::TikTok).unwrap();
        assert!(s2.swap(Platform::TikTok, "b", new()).unwrap().is_none());
        assert!(Store::open(path).unwrap().get(Platform::TikTok).is_none());
    }
}
