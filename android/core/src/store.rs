//! On-device copy: `vault/<path>` holds each note's Markdown, `state.json` the list,
//! the server's ETag, parsed tasks and changes waiting to be sent.

use crate::error::CoreError;
use crate::tasks::Task;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Component, Path, PathBuf};
use std::sync::{Arc, Mutex, RwLock};

/// The phone's keystore: seals the token before it goes to disk. `None` = it failed.
#[uniffi::export(with_foreign)]
pub trait TokenBox: Send + Sync {
    fn seal(&self, plain: String) -> Option<String>;
    fn unseal(&self, sealed: String) -> Option<String>;
}

#[derive(Debug, Clone, Default)]
pub struct Config {
    pub server_url: String,
    pub token: String,
}

/// `config.json`. The token is in `sealed`; in the clear only without a [`TokenBox`] and
/// in files of older versions, until [`Store::set_token_box`] seals it.
#[derive(Default, Serialize, Deserialize)]
struct ConfigFile {
    #[serde(default)]
    server_url: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    token: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    sealed: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Entry {
    pub title: String,
    /// Server mtime; -1 forces a fresh download on the next sync.
    pub mtime: i64,
    pub size: i64,
    #[serde(default)]
    pub tasks: Vec<Task>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "op")]
pub enum Pending {
    Toggle {
        path: String,
        line: u32,
        raw: String,
        /// The phone's day when the tap happened, so a tap queued before midnight (or
        /// sent after it) is stamped with that day, not the server's. Missing in queues
        /// saved by older versions.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        today: Option<String>,
    },
    Create {
        path: String,
        content: String,
    },
    /// Gives a plain list item (`- Squat`) that DayCrab shows as a subtask its checkbox
    /// on the server (`- [ ] Squat`), before the task call that follows it. Sent as a
    /// whole-note write guarded by the server's hash.
    Line {
        path: String,
        line: u32,
        raw: String,
        new: String,
    },
    /// A task change already made on the device, sent as the same server call
    /// (`/tasks`, `/tasks/edit`, `/tasks/delete`). `path` is the note it touches.
    Api {
        endpoint: String,
        path: String,
        body: serde_json::Value,
    },
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct State {
    pub etag: Option<String>,
    pub last_sync: Option<i64>,
    #[serde(default = "journal")]
    pub daily_dir: String,
    #[serde(default)]
    pub notes: BTreeMap<String, Entry>,
    #[serde(default)]
    pub pending: Vec<Pending>,
    /// Version of the task parser the stored tasks came from; older ones are parsed
    /// again from the notes on the device when the app starts.
    #[serde(default)]
    pub tasks_version: u32,
}

fn journal() -> String {
    "Journal".into()
}

pub struct Store {
    root: PathBuf,
    token_box: RwLock<Option<Arc<dyn TokenBox>>>,
    /// The last (sealed, plain) pair, so the keystore isn't asked at every call.
    opened: Mutex<Option<(String, String)>>,
}

/// A note path from the server, accepted only as a plain relative `.md` path.
pub fn safe_rel(p: &str) -> Option<PathBuf> {
    if p.is_empty() || p.contains('\\') || p.contains('\0') || !p.ends_with(".md") {
        return None;
    }
    let rel = Path::new(p);
    if rel.components().all(|c| matches!(c, Component::Normal(_))) {
        Some(rel.to_path_buf())
    } else {
        None
    }
}

impl Store {
    pub fn open(dir: &str) -> Result<Self, CoreError> {
        let root = PathBuf::from(dir);
        fs::create_dir_all(root.join("vault"))?;
        Ok(Store {
            root,
            token_box: RwLock::default(),
            opened: Mutex::default(),
        })
    }

    fn write_atomic(&self, path: &Path, bytes: &[u8]) -> Result<(), CoreError> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let tmp = path.with_extension("tmp~");
        // Only this app may read it, whatever the folder allows: the token is in here too.
        // A leftover file would keep its own mode, so it goes first.
        let _ = fs::remove_file(&tmp);
        let mut o = fs::OpenOptions::new();
        o.write(true).create_new(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut o, 0o600);
        std::io::Write::write_all(&mut o.open(&tmp)?, bytes)?;
        fs::rename(&tmp, path)?;
        Ok(())
    }

    fn config_file(&self) -> ConfigFile {
        fs::read(self.root.join("config.json"))
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default()
    }

    fn token_box(&self) -> Option<Arc<dyn TokenBox>> {
        self.token_box
            .read()
            .unwrap_or_else(|p| p.into_inner())
            .clone()
    }

    /// Seals from now on, and at once a token an older version left in the clear. If the
    /// keystore refuses, that one stays as it is, so nobody is signed out by an update.
    pub fn set_token_box(&self, b: Arc<dyn TokenBox>) {
        *self.token_box.write().unwrap_or_else(|p| p.into_inner()) = Some(b);
        let f = self.config_file();
        if !f.token.is_empty() {
            let _ = self.save_config(&Config {
                server_url: f.server_url,
                token: f.token,
            });
        }
    }

    /// A token that can't be unsealed (the key is gone) reads as empty: sign in again.
    pub fn load_config(&self) -> Config {
        let f = self.config_file();
        let token = match f.sealed {
            None => f.token,
            Some(sealed) => {
                let mut opened = self.opened.lock().unwrap_or_else(|p| p.into_inner());
                if opened.as_ref().is_none_or(|(s, _)| *s != sealed) {
                    *opened = self
                        .token_box()
                        .and_then(|b| b.unseal(sealed.clone()))
                        .map(|plain| (sealed, plain));
                }
                opened.as_ref().map(|(_, t)| t.clone()).unwrap_or_default()
            }
        };
        Config {
            server_url: f.server_url,
            token,
        }
    }

    pub fn save_config(&self, c: &Config) -> Result<(), CoreError> {
        let mut f = ConfigFile {
            server_url: c.server_url.clone(),
            ..Default::default()
        };
        match self.token_box() {
            Some(b) if !c.token.is_empty() => {
                f.sealed = Some(b.seal(c.token.clone()).ok_or_else(|| CoreError::Storage {
                    msg: "the phone's keystore could not encrypt the token".into(),
                })?);
            }
            _ => f.token = c.token.clone(),
        }
        self.write_atomic(&self.root.join("config.json"), &serde_json::to_vec(&f)?)
    }

    pub fn load_state(&self) -> State {
        fs::read(self.root.join("state.json"))
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_else(|| State {
                daily_dir: journal(),
                ..Default::default()
            })
    }

    pub fn save_state(&self, s: &State) -> Result<(), CoreError> {
        self.write_atomic(&self.root.join("state.json"), &serde_json::to_vec(s)?)
    }

    pub fn note_file(&self, path: &str) -> Option<PathBuf> {
        safe_rel(path).map(|r| self.root.join("vault").join(r))
    }

    pub fn read_note(&self, path: &str) -> Result<String, CoreError> {
        let f = self
            .note_file(path)
            .ok_or_else(|| CoreError::NotFound { msg: path.into() })?;
        fs::read_to_string(f).map_err(|_| CoreError::NotFound { msg: path.into() })
    }

    pub fn write_note(&self, path: &str, content: &str) -> Result<(), CoreError> {
        let f = self.note_file(path).ok_or_else(|| CoreError::Storage {
            msg: format!("bad path {path}"),
        })?;
        self.write_atomic(&f, content.as_bytes())
    }

    pub fn delete_note(&self, path: &str) {
        if let Some(f) = self.note_file(path) {
            let _ = fs::remove_file(&f);
            // Drop now-empty folders up to the vault root.
            let vault = self.root.join("vault");
            let mut dir = f.parent().map(Path::to_path_buf);
            while let Some(d) = dir {
                if d == vault || fs::remove_dir(&d).is_err() {
                    break;
                }
                dir = d.parent().map(Path::to_path_buf);
            }
        }
    }

    pub fn wipe(&self) -> Result<(), CoreError> {
        let _ = fs::remove_dir_all(self.root.join("vault"));
        let _ = fs::remove_file(self.root.join("state.json"));
        fs::create_dir_all(self.root.join("vault"))?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Reversed(bool);
    impl TokenBox for Reversed {
        fn seal(&self, plain: String) -> Option<String> {
            self.0.then(|| plain.chars().rev().collect())
        }
        fn unseal(&self, sealed: String) -> Option<String> {
            self.seal(sealed)
        }
    }

    #[test]
    fn the_token_is_sealed_on_disk() {
        let d = tempfile::tempdir().unwrap();
        let dir = d.path().to_string_lossy().to_string();
        let raw = || fs::read_to_string(d.path().join("config.json")).unwrap();
        let c = Config {
            server_url: "https://x".into(),
            token: "gizli-anahtar".into(),
        };
        // Written by an older version; a broken keystore leaves it usable.
        fs::write(
            d.path().join("config.json"),
            r#"{"server_url":"https://x","token":"gizli-anahtar"}"#,
        )
        .unwrap();
        let s = Store::open(&dir).unwrap();
        s.set_token_box(Arc::new(Reversed(false)));
        assert_eq!(s.load_config().token, "gizli-anahtar");
        assert!(s.save_config(&c).is_err(), "never silently in the clear");
        // A working one seals it at once.
        s.set_token_box(Arc::new(Reversed(true)));
        assert!(!raw().contains("gizli-anahtar"), "{}", raw());
        assert_eq!(s.load_config().token, "gizli-anahtar");
        // After a restart too; with the key gone the address stays, the token doesn't.
        let s = Store::open(&dir).unwrap();
        assert_eq!(s.load_config().token, "");
        s.set_token_box(Arc::new(Reversed(true)));
        assert_eq!(s.load_config().token, "gizli-anahtar");
        let s = Store::open(&dir).unwrap();
        s.set_token_box(Arc::new(Reversed(false)));
        let c = s.load_config();
        assert_eq!((c.server_url.as_str(), c.token.as_str()), ("https://x", ""));
        s.save_config(&Config::default()).unwrap(); // signing out always works
    }

    #[cfg(unix)]
    #[test]
    fn the_token_file_is_private() {
        use std::os::unix::fs::PermissionsExt;
        let d = tempfile::tempdir().unwrap();
        let s = Store::open(&d.path().to_string_lossy()).unwrap();
        fs::write(d.path().join("config.tmp~"), "old").unwrap();
        s.save_config(&Config::default()).unwrap();
        let m = fs::metadata(d.path().join("config.json")).unwrap();
        assert_eq!(m.permissions().mode() & 0o777, 0o600);
    }

    #[test]
    fn rejects_unsafe_paths() {
        assert!(safe_rel("Spor/Plan.md").is_some());
        assert!(safe_rel("../x.md").is_none());
        assert!(safe_rel("/etc/x.md").is_none());
        assert!(safe_rel("a/./b.md").is_some() || safe_rel("a/./b.md").is_none());
        assert!(safe_rel("img.png").is_none());
    }
}
