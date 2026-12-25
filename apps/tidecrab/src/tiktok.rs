//! TikTok Login Kit + Display API v2: profile counts and the account's videos.

use super::http::{Http, api_error, float, num, with_query};
use super::{Account, Creds, Platform, Snapshot, Token, Video};
use anyhow::{Result, anyhow, bail};
use serde_json::{Value, json};

const AUTH: &str = "https://www.tiktok.com/v2/auth/authorize/";
const TOKEN: &str = "https://open.tiktokapis.com/v2/oauth/token/";
const API: &str = "https://open.tiktokapis.com/v2";
const SCOPES: &str = "user.info.basic,user.info.profile,user.info.stats,video.list";
const VIDEO_FIELDS: &str = "id,title,video_description,create_time,share_url,duration,view_count,like_count,comment_count,share_count";

pub fn authorize_url(c: &Creds, redirect: &str, state: &str) -> String {
    with_query(
        AUTH,
        &[
            ("client_key", &c.id),
            ("scope", SCOPES),
            ("response_type", "code"),
            ("redirect_uri", redirect),
            ("state", state),
        ],
    )
}

fn token_from(v: &Value) -> Result<Token> {
    let access = v["access_token"].as_str().ok_or_else(|| {
        anyhow!(
            "TikTok gave no access token: {}",
            api_error(v).unwrap_or_else(|| "unknown error".into())
        )
    })?;
    Ok(Token::new(
        access.into(),
        v["refresh_token"].as_str().map(String::from),
        v["expires_in"].as_i64(),
    ))
}

pub fn exchange(h: &Http, c: &Creds, code: &str, redirect: &str) -> Result<Token> {
    let v = h.post_form(
        TOKEN,
        &[
            ("client_key", &c.id),
            ("client_secret", &c.secret),
            ("code", code),
            ("grant_type", "authorization_code"),
            ("redirect_uri", redirect),
        ],
    )?;
    let mut t = token_from(&v)?;
    if let Ok(u) = user(h, &t.access, "display_name,username") {
        t.account = u["username"]
            .as_str()
            .filter(|s| !s.is_empty())
            .map(|s| format!("@{s}"))
            .or_else(|| u["display_name"].as_str().map(String::from));
    }
    Ok(t)
}

pub fn refresh(h: &Http, c: &Creds, refresh_token: &str) -> Result<Token> {
    let v = h
        .post_form(
            TOKEN,
            &[
                ("client_key", &c.id),
                ("client_secret", &c.secret),
                ("grant_type", "refresh_token"),
                ("refresh_token", refresh_token),
            ],
        )
        .map_err(|e| anyhow!("refreshing the TikTok token failed ({e:#}); connect again"))?;
    // The refresh token rotates: the caller stores the new one.
    token_from(&v)
}

/// TikTok answers 200 with `error.code != "ok"` on failures.
fn ok(v: Value) -> Result<Value> {
    match v["error"]["code"].as_str() {
        None | Some("ok") => Ok(v),
        Some(_) => bail!(
            "TikTok: {}",
            api_error(&v).unwrap_or_else(|| "unknown error".into())
        ),
    }
}

fn user(h: &Http, token: &str, fields: &str) -> Result<Value> {
    let v = ok(h.get(
        &format!("{API}/user/info/"),
        &[("fields", fields)],
        Some(token),
    )?)?;
    Ok(v["data"]["user"].clone())
}

pub fn fetch(h: &Http, token: &str, max: usize) -> Result<Snapshot> {
    let u = user(
        h,
        token,
        "open_id,display_name,username,follower_count,following_count,likes_count,video_count",
    )?;
    let username = u["username"].as_str().unwrap_or("").to_string();
    let account = Account {
        name: if username.is_empty() {
            u["display_name"].as_str().unwrap_or("").to_string()
        } else {
            format!("@{username}")
        },
        url: if username.is_empty() {
            String::new()
        } else {
            format!("https://www.tiktok.com/@{username}")
        },
        followers: num(&u["follower_count"]),
        following: num(&u["following_count"]),
        total_likes: num(&u["likes_count"]),
        items: num(&u["video_count"]),
        ..Default::default()
    };

    let mut videos = Vec::new();
    let mut cursor: Option<i64> = None;
    let mut views_sum = 0u64;
    // 20 a page: 50 pages cover the 1000-item maximum; more means a loop.
    for _ in 0..60 {
        let mut body = json!({"max_count": 20});
        if let Some(c) = cursor {
            body["cursor"] = json!(c);
        }
        let v = ok(h.post_json(
            &format!("{API}/video/list/"),
            &[("fields", VIDEO_FIELDS)],
            token,
            &body,
        )?)?;
        let d = &v["data"];
        for it in d["videos"].as_array().into_iter().flatten() {
            let title = it["title"]
                .as_str()
                .filter(|t| !t.trim().is_empty())
                .or(it["video_description"].as_str())
                .unwrap_or("");
            let date = it["create_time"]
                .as_i64()
                .and_then(|t| chrono::DateTime::from_timestamp(t, 0))
                .map(|d| {
                    d.with_timezone(&chrono::Local)
                        .format("%Y-%m-%d")
                        .to_string()
                })
                .unwrap_or_default();
            let url = it["share_url"]
                .as_str()
                .map(String::from)
                .unwrap_or_else(|| {
                    format!(
                        "https://www.tiktok.com/@{username}/video/{}",
                        it["id"].as_str().unwrap_or("")
                    )
                });
            let views = num(&it["view_count"]);
            views_sum += views.unwrap_or(0);
            videos.push(Video {
                id: it["id"].as_str().unwrap_or("").to_string(),
                title: super::clean_title(title),
                url: url.split('?').next().unwrap_or(&url).to_string(),
                date,
                kind: "TikTok".into(),
                duration_s: float(&it["duration"]),
                views,
                likes: num(&it["like_count"]),
                comments: num(&it["comment_count"]),
                shares: num(&it["share_count"]),
                ..Default::default()
            });
            if videos.len() >= max {
                break;
            }
        }
        if videos.len() >= max || !d["has_more"].as_bool().unwrap_or(false) {
            break;
        }
        match d["cursor"].as_i64() {
            Some(c) if Some(c) != cursor => cursor = Some(c),
            _ => break,
        }
    }
    let mut account = account;
    account.total_views = Some(views_sum);
    let mut snap = Snapshot::new(Platform::TikTok, account);
    snap.videos = videos;
    Ok(snap)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn errors_in_200_bodies_are_errors() {
        assert!(ok(json!({"data":{},"error":{"code":"ok","message":""}})).is_ok());
        let e = ok(json!({"error":{"code":"scope_not_authorized","message":"no"}})).unwrap_err();
        assert!(e.to_string().contains("scope_not_authorized"));
    }

    #[test]
    fn consent_url_has_scopes() {
        let c = Creds {
            id: "ck".into(),
            secret: "s".into(),
        };
        let u = authorize_url(&c, "https://n.example/callback/tiktok", "st");
        assert!(u.contains("client_key=ck"));
        assert!(u.contains("user.info.stats"));
    }
}
