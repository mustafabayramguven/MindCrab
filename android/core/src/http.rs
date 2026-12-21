//! Thin client for the MindCrab server's `/api` (bearer token = the web token).

use crate::error::CoreError;
use serde::Deserialize;
use serde_json::Value;
use std::time::Duration;
use ureq::Agent;

const BODY_LIMIT: u64 = 64 << 20;

pub struct Client {
    base: String,
    auth: String,
    agent: Agent,
}

/// Note list entry from `GET /api/tree`.
#[derive(Debug, Clone, Deserialize)]
pub struct RemoteNote {
    pub path: String,
    pub title: String,
    pub mtime: i64,
    pub size: i64,
}

#[derive(Debug, Deserialize)]
struct Tree {
    notes: Vec<RemoteNote>,
}

#[derive(Debug, Deserialize)]
#[allow(dead_code)]
pub struct RemoteNoteBody {
    pub path: String,
    pub title: String,
    pub content: String,
    pub mtime: i64,
    /// The server's hash of `content`, for a write that must not overwrite a newer copy.
    #[serde(default)]
    pub hash: String,
}

pub enum TreeResult {
    NotModified,
    Changed {
        notes: Vec<RemoteNote>,
        etag: Option<String>,
    },
}

impl Client {
    pub fn new(base: &str, token: &str) -> Self {
        let agent: Agent = Agent::config_builder()
            .timeout_connect(Some(Duration::from_secs(15)))
            .timeout_global(Some(Duration::from_secs(60)))
            .http_status_as_error(false)
            .user_agent("MindCrab-Android")
            .build()
            .into();
        Client {
            base: base.trim().trim_end_matches('/').to_string(),
            auth: format!("Bearer {}", token.trim()),
            agent,
        }
    }

    fn url(&self, p: &str) -> String {
        format!("{}/api{p}", self.base)
    }

    fn check(resp: &mut ureq::http::Response<ureq::Body>) -> Result<(), CoreError> {
        let status = resp.status().as_u16();
        if (200..300).contains(&status) || status == 304 {
            return Ok(());
        }
        let msg = resp
            .body_mut()
            .with_config()
            .limit(64 * 1024)
            .read_to_string()
            .ok()
            .and_then(|b| {
                serde_json::from_str::<Value>(&b)
                    .ok()
                    .and_then(|v| v.get("error").and_then(Value::as_str).map(str::to_string))
                    .or(Some(b))
            })
            .unwrap_or_default();
        Err(match status {
            401 | 403 => CoreError::Unauthorized,
            404 => CoreError::NotFound { msg },
            409 => CoreError::Conflict { msg },
            _ => CoreError::Server { status, msg },
        })
    }

    fn net(e: ureq::Error) -> CoreError {
        CoreError::Network { msg: e.to_string() }
    }

    fn read_json<T: serde::de::DeserializeOwned>(
        resp: &mut ureq::http::Response<ureq::Body>,
    ) -> Result<T, CoreError> {
        let body = resp
            .body_mut()
            .with_config()
            .limit(BODY_LIMIT)
            .read_to_string()
            .map_err(Self::net)?;
        serde_json::from_str(&body).map_err(|e| CoreError::Server {
            status: 200,
            msg: format!("unexpected reply: {e}"),
        })
    }

    fn get(&self, p: &str) -> ureq::RequestBuilder<ureq::typestate::WithoutBody> {
        self.agent
            .get(&self.url(p))
            .header("Authorization", &self.auth)
    }

    fn post_json(&self, p: &str, body: &Value) -> Result<Value, CoreError> {
        let mut r = self
            .agent
            .post(&self.url(p))
            .header("Authorization", &self.auth)
            .send_json(body)
            .map_err(Self::net)?;
        Self::check(&mut r)?;
        Self::read_json(&mut r)
    }

    /// `GET /api/session`: checks the address and token, returns the server version
    /// and the daily-notes folder.
    pub fn session(&self) -> Result<(String, String), CoreError> {
        let mut r = self.get("/session").call().map_err(Self::net)?;
        Self::check(&mut r)?;
        let v: Value = Self::read_json(&mut r)?;
        let version = v["version"].as_str().unwrap_or("?").to_string();
        let daily = v["settings"]["daily_dir"]
            .as_str()
            .unwrap_or("Journal")
            .to_string();
        Ok((version, daily))
    }

    /// `GET /api/tree` with `If-None-Match`: an unchanged vault costs a bodyless 304.
    pub fn tree(&self, etag: Option<&str>) -> Result<TreeResult, CoreError> {
        let mut req = self.get("/tree");
        if let Some(t) = etag {
            req = req.header("If-None-Match", t);
        }
        let mut r = req.call().map_err(Self::net)?;
        Self::check(&mut r)?;
        if r.status().as_u16() == 304 {
            return Ok(TreeResult::NotModified);
        }
        let etag = r
            .headers()
            .get("etag")
            .and_then(|v| v.to_str().ok())
            .map(str::to_string);
        let tree: Tree = Self::read_json(&mut r)?;
        Ok(TreeResult::Changed {
            notes: tree.notes,
            etag,
        })
    }

    pub fn note(&self, path: &str) -> Result<RemoteNoteBody, CoreError> {
        let mut r = self
            .get("/note")
            .query("path", path)
            .call()
            .map_err(Self::net)?;
        Self::check(&mut r)?;
        Self::read_json(&mut r)
    }

    /// Ticks or unticks a task. `today` is the phone's day for the `✅` stamp; servers
    /// that predate it ignore the field and use their own day.
    pub fn toggle_task(
        &self,
        path: &str,
        line: u32,
        raw: &str,
        today: Option<&str>,
    ) -> Result<(), CoreError> {
        self.post_json("/tasks/toggle", &toggle_body(path, line, raw, today))
            .map(|_| ())
    }

    /// `PUT /note`: replaces a note, refused (409) when the server copy no longer has
    /// `expected_hash`.
    pub fn put_note(
        &self,
        path: &str,
        content: &str,
        expected_hash: Option<&str>,
    ) -> Result<(), CoreError> {
        let body =
            serde_json::json!({"path": path, "content": content, "expected_hash": expected_hash});
        let mut r = self
            .agent
            .put(&self.url("/note"))
            .header("Authorization", &self.auth)
            .send_json(&body)
            .map_err(Self::net)?;
        Self::check(&mut r)
    }

    /// A task call (`/tasks`, `/tasks/edit`, `/tasks/delete`) with a ready JSON body.
    pub fn task_call(&self, endpoint: &str, body: &Value) -> Result<(), CoreError> {
        self.post_json(endpoint, body).map(|_| ())
    }

    /// Creates a note; returns the path the server stored it under.
    pub fn create_note(&self, path: &str, content: &str) -> Result<String, CoreError> {
        let v = self.post_json(
            "/note",
            &serde_json::json!({"path": path, "content": content}),
        )?;
        Ok(v["path"].as_str().unwrap_or(path).to_string())
    }
}

/// The `/tasks/toggle` body; `today` only when known.
pub(crate) fn toggle_body(path: &str, line: u32, raw: &str, today: Option<&str>) -> Value {
    let mut b = serde_json::json!({"path": path, "line": line, "raw": raw});
    if let Some(d) = today {
        b["today"] = serde_json::json!(d);
    }
    b
}
