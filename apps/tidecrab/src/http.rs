//! Thin blocking HTTP helpers over a `ureq` agent.

use anyhow::{Result, anyhow, bail};
use serde_json::Value;
use std::time::Duration;

pub struct Http {
    agent: ureq::Agent,
}

/// Largest API response read (a page of 50 videos is 100 KB to 1 MB, depending on the
/// descriptions). The whole app is meant to fit in 64 MB of memory.
const MAX_BODY: u64 = 2 << 20;

impl Http {
    pub fn new() -> Http {
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(30)))
            .http_status_as_error(false)
            // Tokens ride in headers and query strings: never follow them elsewhere.
            .max_redirects(0)
            .user_agent("tidecrab")
            .build()
            .into();
        Http { agent }
    }

    /// With the `mock` feature, `https://host/path` goes to
    /// `$TIDECRAB_MOCK/host/path` instead (tests and memory benchmarks only).
    fn url(&self, u: &str) -> String {
        #[cfg(feature = "mock")]
        if let Ok(base) = std::env::var("TIDECRAB_MOCK")
            && let Some(rest) = u.strip_prefix("https://")
        {
            return format!("{}/{rest}", base.trim_end_matches('/'));
        }
        u.to_string()
    }

    pub fn get(&self, url: &str, query: &[(&str, &str)], bearer: Option<&str>) -> Result<Value> {
        let mut req = self.agent.get(self.url(url));
        for (k, v) in query {
            req = req.query(*k, *v);
        }
        if let Some(b) = bearer {
            req = req.header("Authorization", &format!("Bearer {b}"));
        }
        read(req.call(), url)
    }

    /// GET with extra headers (TikTok API for Business sends its token as `Access-Token`).
    pub fn get_with(
        &self,
        url: &str,
        query: &[(&str, &str)],
        headers: &[(&str, &str)],
    ) -> Result<Value> {
        let mut req = self.agent.get(self.url(url));
        for (k, v) in query {
            req = req.query(*k, *v);
        }
        for (k, v) in headers {
            req = req.header(*k, *v);
        }
        read(req.call(), url)
    }

    /// POST a JSON body without a bearer token.
    pub fn post_json_plain(&self, url: &str, body: &Value) -> Result<Value> {
        let req = self
            .agent
            .post(self.url(url))
            .header("Accept", "application/json");
        read(req.send_json(body), url)
    }

    pub fn post_form(&self, url: &str, form: &[(&str, &str)]) -> Result<Value> {
        let req = self
            .agent
            .post(self.url(url))
            .header("Accept", "application/json");
        read(req.send_form(form.iter().copied()), url)
    }

    pub fn post_json(
        &self,
        url: &str,
        query: &[(&str, &str)],
        bearer: &str,
        body: &Value,
    ) -> Result<Value> {
        let mut req = self.agent.post(self.url(url));
        for (k, v) in query {
            req = req.query(*k, *v);
        }
        let req = req.header("Authorization", &format!("Bearer {bearer}"));
        read(req.send_json(body), url)
    }
}

/// `scheme://host/path` of a URL, without the query (which may hold a token).
fn short(url: &str) -> &str {
    url.split('?').next().unwrap_or(url)
}

fn read(res: Result<ureq::http::Response<ureq::Body>, ureq::Error>, url: &str) -> Result<Value> {
    let mut resp = res.map_err(|e| match e {
        ureq::Error::Timeout(_) => anyhow!("{}: timed out", short(url)),
        e => anyhow!("{}: {}", short(url), scrub(&e.to_string())),
    })?;
    let status = resp.status().as_u16();
    let text = resp
        .body_mut()
        .with_config()
        .limit(MAX_BODY)
        .read_to_string()
        .map_err(|e| anyhow!("{}: reading response: {e}", short(url)))?;
    let v: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
    if !(200..300).contains(&status) {
        let msg = api_error(&v).unwrap_or_else(|| text.chars().take(200).collect());
        bail!("{} → HTTP {status}: {}", short(url), scrub(&msg));
    }
    if v.is_null() {
        bail!("{}: response is not JSON", short(url));
    }
    Ok(v)
}

/// The human message of a Google, Meta or TikTok error body.
pub fn api_error(v: &Value) -> Option<String> {
    let e = &v["error"];
    if let Some(s) = e.as_str() {
        // OAuth style: {"error":"invalid_grant","error_description":"…"}
        let d = v["error_description"].as_str().unwrap_or("");
        return Some(format!("{s} {d}").trim().to_string());
    }
    let msg = e["message"].as_str().filter(|m| !m.is_empty())?;
    Some(match e["code"].as_str().or(e["type"].as_str()) {
        Some(c) if c != "ok" => format!("{c}: {msg}"),
        _ => msg.to_string(),
    })
}

/// Drops anything that looks like a secret from error text (it reaches logs and the UI):
/// `…token=`, `…secret=`, `code=` parameters and any long run of random characters.
pub fn scrub(s: &str) -> String {
    let part = |c: char| c.is_ascii_alphanumeric() || "-_./+=~|%&?".contains(c);
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while !rest.is_empty() {
        let end = rest.find(|c| !part(c)).unwrap_or(rest.len());
        let (run, tail) = rest.split_at(end);
        let low = run.to_ascii_lowercase();
        let named = ["token=", "secret=", "code=", "key="]
            .iter()
            .any(|k| low.contains(k));
        let random = run.len() >= 32
            && run.chars().any(|c| c.is_ascii_digit())
            && run.chars().any(|c| c.is_ascii_alphabetic());
        out.push_str(if named || random { "<redacted>" } else { run });
        let gap = tail.find(part).unwrap_or(tail.len());
        out.push_str(&tail[..gap]);
        rest = &tail[gap..];
    }
    out
}

/// An id a platform gave us, safe to put into a request path.
pub fn is_id(s: &str) -> bool {
    (1..=64).contains(&s.len())
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

/// Percent-encodes a query value.
pub fn enc(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char)
            }
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

/// `base?k=v&…` with encoded values.
pub fn with_query(base: &str, q: &[(&str, &str)]) -> String {
    let qs: Vec<String> = q.iter().map(|(k, v)| format!("{k}={}", enc(v))).collect();
    format!("{base}?{}", qs.join("&"))
}

/// A JSON number or numeric string as u64 (Google sends counts as strings).
pub fn num(v: &Value) -> Option<u64> {
    match v {
        Value::Number(n) => n.as_u64().or_else(|| n.as_f64().map(|f| f.max(0.0) as u64)),
        Value::String(s) => s.trim().parse().ok(),
        _ => None,
    }
}

pub fn float(v: &Value) -> Option<f64> {
    match v {
        Value::Number(n) => n.as_f64(),
        Value::String(s) => s.trim().parse().ok(),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn encodes_queries() {
        assert_eq!(enc("a b&c/é"), "a%20b%26c%2F%C3%A9");
        assert_eq!(
            with_query("https://x/y", &[("a", "1 2")]),
            "https://x/y?a=1%202"
        );
    }

    #[test]
    fn reads_api_errors() {
        assert_eq!(
            api_error(&json!({"error":{"code":403,"message":"quota"}})).as_deref(),
            Some("quota")
        );
        assert_eq!(
            api_error(&json!({"error":"invalid_grant","error_description":"Bad"})).as_deref(),
            Some("invalid_grant Bad")
        );
        assert_eq!(
            api_error(&json!({"error":{"code":"access_token_invalid","message":"expired"}}))
                .as_deref(),
            Some("access_token_invalid: expired")
        );
        assert_eq!(
            api_error(&json!({"error":{"code":"ok","message":""}})),
            None
        );
        for secret in [
            "x?access_token=abc y",
            "bad client_secret=short",
            "Invalid code=4/abc.",
            r#"{"client_secret":"0123456789abcdef0123456789abcdef"}"#,
            "refresh 1//0gAbCdEfGhIjKlMnOpQrStUvWxYz012345 expired",
        ] {
            assert!(scrub(secret).contains("<redacted>"), "{secret}");
        }
        assert_eq!(
            scrub("Quota  exceeded for 1234, see the docs."),
            "Quota  exceeded for 1234, see the docs."
        );
        assert!(is_id("17895_x-Y") && !is_id("") && !is_id("../me") && !is_id("1?a=b"));
    }

    #[test]
    fn parses_numbers() {
        assert_eq!(num(&json!("1234")), Some(1234));
        assert_eq!(num(&json!(5)), Some(5));
        assert_eq!(num(&json!(null)), None);
    }
}
