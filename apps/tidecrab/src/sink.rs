//! Where the notes go: a MindCrab server (over its MCP endpoint, with a connection key
//! the user makes in MindCrab) or a vault folder on this machine.

use anyhow::{Result, anyhow, bail};
use std::sync::Arc;

/// Outcome of a write that names the version it replaces.
pub enum Written {
    Ok,
    /// The note changed since it was read: read again and retry.
    Conflict,
}

pub trait Sink: Send + Sync {
    /// The note's text and version hash, or `None` when it doesn't exist yet.
    fn read(&self, path: &str) -> Result<Option<(String, String)>>;
    /// Writes `content`; `expected` is the hash from [`Sink::read`], `None` for a new note.
    fn write(&self, path: &str, content: &str, expected: Option<&str>) -> Result<Written>;
    /// Human-readable target, for the status page.
    fn describe(&self) -> String;
}

// ------------------------------------------------------------------ local vault

/// A vault folder on this machine (no MindCrab server needed).
pub struct Local {
    app: Arc<crab_core::App>,
}

impl Local {
    pub fn open(vault: &std::path::Path, data: std::path::PathBuf) -> Result<Local> {
        let app = crab_core::App::open_with_db(
            vault,
            Some(data),
            "tidecrab-vault.db",
            crab_core::Settings::default(),
            None,
        )?;
        Ok(Local { app: Arc::new(app) })
    }
}

impl Sink for Local {
    fn read(&self, path: &str) -> Result<Option<(String, String)>> {
        if !self.app.vault.exists(path) {
            return Ok(None);
        }
        let text = self.app.vault.read(path)?;
        let hash = crab_core::index::hash(&text);
        Ok(Some((text, hash)))
    }

    fn write(&self, path: &str, content: &str, expected: Option<&str>) -> Result<Written> {
        match self
            .app
            .write_note(path, content, Some(expected.unwrap_or("new")), "tidecrab")
        {
            Ok(_) => Ok(Written::Ok),
            Err(crab_core::AppError::Conflict(_)) => Ok(Written::Conflict),
            Err(e) => Err(anyhow!("{path}: {e}")),
        }
    }

    fn describe(&self) -> String {
        format!("folder {}", self.app.vault.root().display())
    }
}

// ------------------------------------------------------------------ MindCrab

/// A MindCrab server, reached through its MCP endpoint with a connection key.
/// Make the key in MindCrab (Settings > Connections) limited to the stats folder,
/// so TideCrab can't read or change anything else.
pub struct MindCrab {
    url: String,
    key: String,
    agent: ureq::Agent,
}

const PROTOCOL: &str = "2025-06-18";

impl MindCrab {
    pub fn new(base: &str, key: &str) -> Result<MindCrab> {
        let base = base.trim().trim_end_matches('/');
        if !(base.starts_with("http://") || base.starts_with("https://")) {
            bail!("TIDECRAB_MINDCRAB_URL must start with http:// or https://");
        }
        let url = if base.ends_with("/mcp") {
            base.to_string()
        } else {
            format!("{base}/mcp")
        };
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .timeout_global(Some(std::time::Duration::from_secs(60)))
            .http_status_as_error(false)
            .max_redirects(0)
            .user_agent("tidecrab")
            .build()
            .into();
        Ok(MindCrab {
            url,
            key: key.trim().to_string(),
            agent,
        })
    }

    /// Calls one MCP tool; returns its text and whether MindCrab flagged it as an error.
    fn call(&self, tool: &str, args: serde_json::Value) -> Result<(String, bool)> {
        let body = serde_json::json!({
            "jsonrpc": "2.0", "id": 1, "method": "tools/call",
            "params": {"name": tool, "arguments": args}
        });
        let res = self
            .agent
            .post(&self.url)
            .header("Authorization", &format!("Bearer {}", self.key))
            .header("MCP-Protocol-Version", PROTOCOL)
            .header("Accept", "application/json, text/event-stream")
            .send_json(&body)
            .map_err(|e| anyhow!("MindCrab unreachable ({}): {e}", self.url))?;
        let status = res.status().as_u16();
        let mut res = res;
        let v: serde_json::Value = res
            .body_mut()
            .with_config()
            // A note is at most 5 MB.
            .limit(6 << 20)
            .read_json()
            .map_err(|e| anyhow!("MindCrab answered {status} without JSON: {e}"))?;
        if status == 401 || status == 403 {
            bail!("MindCrab refused the key (HTTP {status}); check TIDECRAB_MINDCRAB_KEY");
        }
        if let Some(e) = v.get("error") {
            bail!(
                "MindCrab error: {}",
                e["message"].as_str().unwrap_or("unknown")
            );
        }
        let r = &v["result"];
        let text = r["content"][0]["text"].as_str().unwrap_or("").to_string();
        Ok((text, r["isError"].as_bool().unwrap_or(false)))
    }
}

/// Splits `read_note` output (`path: …\nhash: …\n…\n-----\n<content>`).
/// `(path, content, hash)` from a `read_note` answer.
fn parse_read(text: &str) -> Option<(String, String, String)> {
    let (head, content) = text.split_once("-----\n")?;
    let field = |k: &str| {
        head.lines()
            .find_map(|l| l.strip_prefix(k))
            .map(|v| v.trim().to_string())
    };
    Some((field("path: ")?, content.to_string(), field("hash: ")?))
}

impl Sink for MindCrab {
    fn read(&self, path: &str) -> Result<Option<(String, String)>> {
        let (text, err) = self.call("read_note", serde_json::json!({"path": path}))?;
        if err {
            // "note not found: ..." or "no note matches '...'" (also what a note
            // outside the key's folders looks like).
            if text.contains("not found") || text.contains("no note matches") {
                return Ok(None);
            }
            bail!("{}", text.trim_start_matches("Error: "));
        }
        let (found, content, hash) =
            parse_read(&text).ok_or_else(|| anyhow!("unexpected read_note answer for {path}"))?;
        // read_note also finds notes by title; only the exact path is ours.
        if found != path {
            return Ok(None);
        }
        Ok(Some((content, hash)))
    }

    fn write(&self, path: &str, content: &str, expected: Option<&str>) -> Result<Written> {
        let (text, err) = self.call(
            "write_note",
            serde_json::json!({"path": path, "content": content, "expected_hash": expected.unwrap_or("new")}),
        )?;
        if !err {
            return Ok(Written::Ok);
        }
        if text.contains("changed by someone else") || text.contains("already exists") {
            return Ok(Written::Conflict);
        }
        bail!("{}", text.trim_start_matches("Error: "))
    }

    fn describe(&self) -> String {
        format!("MindCrab {}", self.url.trim_end_matches("/mcp"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn read_note_output_parses() {
        let t =
            "path: Sosyal/Videolar.md\nhash: abc123\nmodified: now\n-----\n# Videolar\n\n| a |\n";
        let (p, c, h) = parse_read(t).unwrap();
        assert_eq!(p, "Sosyal/Videolar.md");
        assert_eq!(h, "abc123");
        assert_eq!(c, "# Videolar\n\n| a |\n");
        assert!(MindCrab::new("ftp://x", "k").is_err());
        assert_eq!(
            MindCrab::new("http://mindcrab:3436/", "k").unwrap().url,
            "http://mindcrab:3436/mcp"
        );
    }

    #[test]
    fn local_sink_detects_conflicts() {
        let d = tempfile::tempdir().unwrap();
        let s = Local::open(d.path(), d.path().join(".tidecrab")).unwrap();
        assert!(s.read("A/b.md").unwrap().is_none());
        assert!(matches!(s.write("A/b.md", "x", None).unwrap(), Written::Ok));
        assert!(matches!(
            s.write("A/b.md", "y", None).unwrap(),
            Written::Conflict
        ));
        let (_, h) = s.read("A/b.md").unwrap().unwrap();
        assert!(matches!(
            s.write("A/b.md", "y", Some(&h)).unwrap(),
            Written::Ok
        ));
    }
}
