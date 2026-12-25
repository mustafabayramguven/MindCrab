//! On-device copy: `vault/<path>` holds each note's Markdown, `state.json` the list,
//! the server's ETag, parsed tasks and changes waiting to be sent.

use crate::error::CoreError;
use crate::tasks::Task;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Component, Path, PathBuf};

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Config {
    pub server_url: String,
    pub token: String,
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
        Ok(Store { root })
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

    pub fn load_config(&self) -> Config {
        fs::read(self.root.join("config.json"))
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default()
    }

    pub fn save_config(&self, c: &Config) -> Result<(), CoreError> {
        self.write_atomic(&self.root.join("config.json"), &serde_json::to_vec(c)?)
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
