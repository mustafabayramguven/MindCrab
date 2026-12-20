//! Lifecycle hooks for AI clients that run a command on session events
//! (Claude Code, Codex and others using the same hook format).
//!
//! `mindcrab hook session-start` prints the tiny memory index plus the current
//! project's latest checkpoint (~100 tokens, once per session and again after
//! the client compacts its context). `mindcrab hook prompt` stays silent unless
//! the user's message looks like a correction or a lasting preference; then it
//! adds one short reminder. Nothing is injected into ordinary messages, nothing
//! is saved by the hook itself, and a hook never fails the client: on any error
//! it prints nothing and exits 0.
//!
//! With `MINDCRAB_URL` the hook talks to a running server over MCP (with the
//! connection token, so that connection's folders, privacy and profile apply);
//! otherwise it opens the vault locally like `mindcrab mcp`.

use crate::app::App;
use crate::mcp::{self, Session};
use crate::memory::{clip_tokens, est_tokens, fold};
use serde_json::{Value, json};
use std::time::Duration;

/// Where the hook reads memory from.
pub enum Backend<'a> {
    Remote { url: String, token: String },
    Local(&'a App, crate::scope::Profile),
}

impl Backend<'_> {
    fn call(&self, tool: &str, args: Value) -> anyhow::Result<String> {
        match self {
            Backend::Local(app, profile) => {
                let mut s = Session::new(
                    crate::scope::Scope::full("hook", false, false).with_profile(*profile),
                    false,
                );
                s.client = "hook".into();
                mcp::call_tool(app, &s, tool, &args).map_err(|e| anyhow::anyhow!("{e}"))
            }
            Backend::Remote { url, token } => {
                let agent: ureq::Agent = ureq::Agent::config_builder()
                    .timeout_global(Some(Duration::from_secs(4)))
                    .http_status_as_error(false)
                    .max_redirects(0)
                    .build()
                    .into();
                let endpoint =
                    format!("{}/mcp", url.trim_end_matches('/').trim_end_matches("/mcp"));
                let body = json!({"jsonrpc":"2.0","id":1,"method":"tools/call",
                                  "params":{"name": tool, "arguments": args}});
                let mut resp = agent
                    .post(&endpoint)
                    .header("authorization", &format!("Bearer {token}"))
                    .header("accept", "application/json, text/event-stream")
                    .send_json(&body)?;
                if !resp.status().is_success() {
                    anyhow::bail!("{endpoint} returned {}", resp.status());
                }
                let v: Value = resp.body_mut().read_json()?;
                let res = &v["result"];
                if res["isError"] == true || v.get("error").is_some() {
                    anyhow::bail!("tool error: {}", v);
                }
                Ok(res["content"][0]["text"].as_str().unwrap_or("").to_string())
            }
        }
    }
}

/// Options from the command line / environment.
pub struct Opts {
    /// Project name; default: the folder name of the client's working directory.
    pub project: Option<String>,
    /// Token budget of the session-start text.
    pub budget: usize,
    /// Print plain text instead of the `hookSpecificOutput` JSON.
    pub plain: bool,
}

/// Runs one hook. `input` is the JSON the client sends on stdin (may be empty).
/// Returns what to print (None: print nothing).
pub fn run(event: &str, input: &str, backend: &Backend, o: &Opts) -> Option<String> {
    let v: Value = serde_json::from_str(input).unwrap_or(json!({}));
    let (name, text) = match event {
        "session-start" | "SessionStart" => ("SessionStart", session_start(&v, backend, o)?),
        "prompt" | "UserPromptSubmit" => ("UserPromptSubmit", prompt(&v)?),
        _ => return None,
    };
    Some(if o.plain {
        text
    } else {
        json!({"hookSpecificOutput": {"hookEventName": name, "additionalContext": text}})
            .to_string()
    })
}

fn project_of(v: &Value, o: &Opts) -> Option<String> {
    o.project
        .clone()
        .filter(|p| !p.trim().is_empty())
        .or_else(|| {
            let cwd = v["cwd"].as_str()?;
            let name = std::path::Path::new(cwd).file_name()?.to_str()?;
            Some(name.to_string())
        })
}

fn session_start(v: &Value, backend: &Backend, o: &Opts) -> Option<String> {
    let index = match backend.call("memory_overview", json!({})) {
        Ok(t) => t,
        Err(e) => {
            eprintln!("mindcrab hook: {e:#}");
            return None;
        }
    };
    let mut lines = Vec::new();
    if v["source"] == "compact" {
        lines.push(
            "Context was compacted: memory read earlier is gone; read again without since."
                .to_string(),
        );
    }
    lines.push(format!("MindCrab memory: {index}"));
    if let Some(p) = project_of(v, o)
        && let Ok(t) = backend.call(
            "memory_overview",
            json!({"project": p, "limit": 2, "budget": o.budget.saturating_sub(est_tokens(&index)).clamp(50, 400)}),
        )
    {
        let facts: Vec<&str> = t.lines().filter(|l| l.starts_with('^')).collect();
        if !facts.is_empty() {
            lines.push(format!("Project {p}:"));
            lines.extend(facts.into_iter().map(String::from));
        }
    }
    // Whole lines within the budget; the first is always kept (clipped if needed).
    let mut out: Vec<String> = Vec::new();
    let mut spent = 0;
    for l in lines {
        let t = est_tokens(&l) + 1;
        if out.is_empty() {
            let l = clip_tokens(&l, o.budget.saturating_sub(1));
            spent += est_tokens(&l) + 1;
            out.push(l);
        } else if spent + t <= o.budget {
            spent += t;
            out.push(l);
        }
    }
    Some(out.join("\n"))
}

/// Phrases that usually start a correction or state a lasting preference
/// (folded: lower case, Turkish letters plain).
const CUE_START: &[&str] = &["hayir", "yok ", "yok,", "no,", "no ", "nope", "wrong"];
const CUE_ANY: &[&str] = &[
    "yanlis anladin",
    "yanlis yaptin",
    "yanlis oldu",
    "oyle degil",
    "boyle degil",
    "bundan sonra",
    "her zaman",
    "hicbir zaman",
    "asla ",
    "tercih ederim",
    "tercih ediyorum",
    "istemiyorum",
    "demistim",
    "soylemistim",
    "bir daha boyle",
    "that s wrong",
    "thats wrong",
    "that is wrong",
    "from now on",
    "i prefer",
    "i told you",
    "don t ever",
    "never do",
    "stop doing",
];

/// True when a short user message looks like a correction or a lasting
/// preference. Long messages (pasted text) are never flagged.
pub fn correction_cue(prompt: &str) -> bool {
    if prompt.chars().count() > 500 {
        return false;
    }
    let f = format!("{} ", fold(prompt));
    CUE_START.iter().any(|c| f.starts_with(c)) || CUE_ANY.iter().any(|c| f.contains(c))
}

fn prompt(v: &Value) -> Option<String> {
    let p = v["prompt"].as_str()?;
    correction_cue(p).then(|| {
        "MindCrab: possible correction or lasting preference. If it should hold later, \
         remember it (kind correction or rule), or ask the user first."
            .to_string()
    })
}

/// Hook settings for a client (Claude Code `settings.json`, Codex `hooks.json`).
pub fn config(client: &str, exe: &str) -> Value {
    let q = if exe.contains(' ') {
        format!("\"{exe}\"")
    } else {
        exe.to_string()
    };
    let entry = |cmd: &str, timeout: u32| json!([{"hooks": [{"type": "command", "command": format!("{q} hook {cmd}"), "timeout": timeout}]}]);
    let mut v = json!({"hooks": {
        "SessionStart": entry("session-start", 10),
        "UserPromptSubmit": entry("prompt", 5),
    }});
    if client == "claude" || client == "claude-code" {
        // Claude Code passes these to hook commands; Codex reads them from the shell.
        v["env"] =
            json!({"MINDCRAB_URL": "https://notes.example.com", "MINDCRAB_HOOK_TOKEN": "mcc_…"});
    }
    v
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::Settings;

    #[test]
    fn cues() {
        for p in [
            "Hayır, öyle değil",
            "yanlış anladın, Rust olacak",
            "Bundan sonra cevaplar kısa olsun",
            "No, use tabs",
            "From now on answer in Turkish",
            "I told you not to do that",
            "bunu bir daha böyle yapma",
        ] {
            assert!(correction_cue(p), "{p}");
        }
        for p in [
            "Bugün hava nasıl?",
            "Nobody knows",
            "Rust ile bir CLI yaz",
            "noktalama işaretlerini düzelt",
        ] {
            assert!(!correction_cue(p), "{p}");
        }
        assert!(!correction_cue(&format!(
            "hayır {}",
            "uzun metin ".repeat(80)
        )));
    }

    #[test]
    fn session_start_and_prompt_hooks() {
        let d = tempfile::tempdir().unwrap();
        let app = App::open(d.path(), None, Settings::default()).unwrap();
        app.write_note("MEMORY.md", "# Memory\n", None, "seed")
            .unwrap();
        let input = crate::memory::MemInput {
            fact: String::new(),
            project: Some("mindcrab".into()),
            checkpoint: crate::memory::Checkpoint::from_json(
                &json!({"done":"Hafıza P1 bitti","next":"Hook'lar"}),
            ),
            source: "mcp:test".into(),
            ..Default::default()
        };
        app.remember_record(&input, None, crate::scope::Profile::Manual, false)
            .unwrap();
        let b = Backend::Local(&app, crate::scope::Profile::Manual);
        let o = Opts {
            project: None,
            budget: 150,
            plain: false,
        };
        let out = run(
            "session-start",
            r#"{"cwd":"/home/u/code/mindcrab","source":"startup"}"#,
            &b,
            &o,
        )
        .unwrap();
        let v: Value = serde_json::from_str(&out).unwrap();
        let text = v["hookSpecificOutput"]["additionalContext"]
            .as_str()
            .unwrap();
        assert_eq!(v["hookSpecificOutput"]["hookEventName"], "SessionStart");
        assert!(
            text.contains("MindCrab memory: {") && text.contains("Project mindcrab:"),
            "{text}"
        );
        assert!(
            text.contains("done: Hafıza P1 bitti; next: Hook'lar"),
            "{text}"
        );
        assert!(est_tokens(text) <= 150, "{text}");
        // After compaction the client is told its earlier reads are gone.
        let out = run(
            "session-start",
            r#"{"cwd":"/x/other","source":"compact"}"#,
            &b,
            &Opts { plain: true, ..o },
        )
        .unwrap();
        assert!(
            out.starts_with("Context was compacted") && !out.contains("Project"),
            "{out}"
        );
        // Ordinary messages get nothing; corrections a short reminder.
        let o = Opts {
            project: None,
            budget: 150,
            plain: true,
        };
        assert!(run("prompt", r#"{"prompt":"Bir README yaz"}"#, &b, &o).is_none());
        let r = run(
            "prompt",
            r#"{"prompt":"hayır, bundan sonra tab kullan"}"#,
            &b,
            &o,
        )
        .unwrap();
        assert!(r.contains("remember") && est_tokens(&r) < 50, "{r}");
        // Garbage input or unknown events never fail.
        assert!(run("prompt", "not json", &b, &o).is_none());
        assert!(run("whatever", "{}", &b, &o).is_none());
    }

    #[test]
    fn config_shape() {
        let c = config("claude", "/usr/local/bin/mindcrab");
        assert_eq!(
            c["hooks"]["SessionStart"][0]["hooks"][0]["command"],
            "/usr/local/bin/mindcrab hook session-start"
        );
        assert!(c["env"]["MINDCRAB_URL"].is_string());
        let c = config("codex", "/opt/my apps/mindcrab");
        assert_eq!(
            c["hooks"]["UserPromptSubmit"][0]["hooks"][0]["command"],
            "\"/opt/my apps/mindcrab\" hook prompt"
        );
        assert!(c.get("env").is_none());
    }
}
