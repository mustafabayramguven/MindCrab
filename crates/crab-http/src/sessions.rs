//! Browser logins: random ids in the cookie, their hashes in one file in the data folder.
//!
//! The cookie never holds the access token, logging out ends the session on the server,
//! and a new access token ends them all (the token is part of the hash). Apps that share
//! a data folder share the file, so one login still opens each of them.

use crate::auth::token_hash;
use anyhow::{Context, Result, anyhow};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

/// How long a login lasts.
pub const SESSION_SECS: i64 = 180 * 24 * 60 * 60;
/// Most sessions kept; the ones that end first make room.
const MAX_SESSIONS: usize = 200;

/// Hash of the session id → when it ends (Unix seconds).
type Map = BTreeMap<String, i64>;

pub struct Sessions {
    file: PathBuf,
    secret: String,
}

fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64)
}

impl Sessions {
    /// `token` is the access token these logins were made with.
    pub fn new(file: PathBuf, token: &str) -> Self {
        Self {
            file,
            secret: token_hash(token),
        }
    }

    fn key(&self, id: &str) -> String {
        token_hash(&format!("{}:{id}", self.secret))
    }

    fn load(&self) -> Result<Map> {
        match std::fs::read(&self.file) {
            Ok(b) => serde_json::from_slice(&b)
                .with_context(|| format!("reading {}", self.file.display())),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Map::new()),
            Err(e) => Err(e).with_context(|| format!("reading {}", self.file.display())),
        }
    }

    /// Reads, changes and writes the file under a lock other processes honour too.
    fn change(&self, f: impl FnOnce(&mut Map)) -> Result<()> {
        let lock = std::fs::OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(self.file.with_extension("lock"))?;
        lock.lock()?;
        // A damaged file only means logging in again.
        let mut map = self.load().unwrap_or_else(|e| {
            tracing::error!("{e:#}; starting over");
            Map::new()
        });
        let now = now();
        map.retain(|_, end| *end > now);
        f(&mut map);
        while map.len() > MAX_SESSIONS
            && let Some(first) = map.iter().min_by_key(|(_, end)| **end)
        {
            let first = first.0.clone();
            map.remove(&first);
        }
        crab_core::app::write_private(&self.file, &serde_json::to_vec(&map)?)
    }

    /// Starts a session and returns its id, for the cookie.
    pub fn create(&self) -> Result<String> {
        let mut b = [0u8; 32];
        getrandom::fill(&mut b).map_err(|e| anyhow!("random: {e}"))?;
        let id = format!("s_{}", hex::encode(b));
        self.change(|m| {
            m.insert(self.key(&id), now() + SESSION_SECS);
        })?;
        Ok(id)
    }

    /// Read from the file every time, so a logout in one app counts in all of them.
    pub fn valid(&self, id: &str) -> bool {
        id.starts_with("s_")
            && self
                .load()
                .inspect_err(|e| tracing::error!("{e:#}"))
                .is_ok_and(|m| m.get(&self.key(id)).is_some_and(|end| *end > now()))
    }

    pub fn revoke(&self, id: &str) -> Result<()> {
        if !self.valid(id) {
            return Ok(());
        }
        self.change(|m| {
            m.remove(&self.key(id));
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sessions_end_on_logout_and_with_the_token() {
        let d = tempfile::tempdir().unwrap();
        let file = d.path().join("sessions.json");
        let s = Sessions::new(file.clone(), "token-one");
        assert!(!s.valid("") && !s.valid("s_") && !s.valid("token-one"));
        let (a, b) = (s.create().unwrap(), s.create().unwrap());
        // Another app on the same data folder.
        let other = Sessions::new(file.clone(), "token-one");
        assert!(other.valid(&a) && other.valid(&b));
        let text = std::fs::read_to_string(&file).unwrap();
        assert!(!text.contains(&a[2..]) && !text.contains("token-one"));
        other.revoke(&a).unwrap();
        assert!(!s.valid(&a) && s.valid(&b));
        assert!(!Sessions::new(file.clone(), "token-two").valid(&b));
        // Ended ones are refused, and the file stays small.
        s.change(|m| {
            m.insert(s.key(&b), now() - 1);
        })
        .unwrap();
        assert!(!s.valid(&b));
        for _ in 0..MAX_SESSIONS + 3 {
            s.create().unwrap();
        }
        assert_eq!(s.load().unwrap().len(), MAX_SESSIONS);
        std::fs::write(&file, "{broken").unwrap();
        assert!(!s.valid(&b));
        assert!(s.valid(&s.create().unwrap()));
    }
}
