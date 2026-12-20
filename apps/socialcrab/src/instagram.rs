//! Instagram API with Instagram Login (graph.instagram.com): profile counts,
//! media list and per-media insights. Needs a Business or Creator account.

use super::http::{Http, float, num, with_query};
use super::{Account, Creds, Platform, Snapshot, Token, Video};
use anyhow::{Result, anyhow, bail};
use serde_json::Value;

const AUTH: &str = "https://www.instagram.com/oauth/authorize";
const CODE: &str = "https://api.instagram.com/oauth/access_token";
const GRAPH: &str = "https://graph.instagram.com";
const VERSION: &str = "v26.0";
const SCOPES: &str = "instagram_business_basic,instagram_business_manage_insights";

pub fn authorize_url(c: &Creds, redirect: &str, state: &str) -> String {
    with_query(
        AUTH,
        &[
            ("client_id", &c.id),
            ("redirect_uri", redirect),
            ("response_type", "code"),
            ("scope", SCOPES),
            ("state", state),
        ],
    )
}

/// Code → short-lived token → long-lived (60 day) token.
pub fn exchange(h: &Http, c: &Creds, code: &str, redirect: &str) -> Result<Token> {
    let code = code.trim_end_matches("#_");
    let v = h.post_form(
        CODE,
        &[
            ("client_id", &c.id),
            ("client_secret", &c.secret),
            ("grant_type", "authorization_code"),
            ("redirect_uri", redirect),
            ("code", code),
        ],
    )?;
    // Documented as {"data":[{access_token,user_id,permissions}]}; older apps get it flat.
    let d = if v["data"].is_array() {
        &v["data"][0]
    } else {
        &v
    };
    let short = d["access_token"]
        .as_str()
        .ok_or_else(|| anyhow!("Instagram gave no access token"))?;
    let l = h.get(
        &format!("{GRAPH}/access_token"),
        &[
            ("grant_type", "ig_exchange_token"),
            ("client_secret", &c.secret),
            ("access_token", short),
        ],
        None,
    )?;
    let mut t = long_token(&l)?;
    if let Ok(me) = h.get(
        &format!("{GRAPH}/{VERSION}/me"),
        &[("fields", "username"), ("access_token", &t.access)],
        None,
    ) {
        t.account = me["username"].as_str().map(|u| format!("@{u}"));
    }
    Ok(t)
}

fn long_token(v: &Value) -> Result<Token> {
    let access = v["access_token"]
        .as_str()
        .ok_or_else(|| anyhow!("Instagram gave no long-lived token"))?;
    Ok(Token::long_lived(access.into(), v["expires_in"].as_i64()))
}

pub fn refresh(h: &Http, token: &str) -> Result<Token> {
    let v = h.get(
        &format!("{GRAPH}/refresh_access_token"),
        &[("grant_type", "ig_refresh_token"), ("access_token", token)],
        None,
    )?;
    long_token(&v)
}

/// Insight metrics that exist for each kind of media.
fn metrics(product: &str, media_type: &str) -> Option<&'static str> {
    match (product, media_type) {
        (_, _) if product == "STORY" => None,
        ("REELS", _) => Some("views,reach,saved,shares,ig_reels_avg_watch_time"),
        (_, "VIDEO" | "IMAGE" | "CAROUSEL_ALBUM") => Some("views,reach,saved,shares"),
        _ => None,
    }
}

fn kind(product: &str, media_type: &str) -> &'static str {
    match (product, media_type) {
        ("REELS", _) => "Reel",
        (_, "CAROUSEL_ALBUM") => "Albüm",
        (_, "VIDEO") => "Video",
        _ => "Gönderi",
    }
}

pub fn fetch(h: &Http, token: &str, max: usize) -> Result<Snapshot> {
    let mut notes = Vec::new();
    let me = h.get(
        &format!("{GRAPH}/{VERSION}/me"),
        &[
            (
                "fields",
                "user_id,username,followers_count,follows_count,media_count",
            ),
            ("access_token", token),
        ],
        None,
    )?;
    let username = me["username"].as_str().unwrap_or("").to_string();
    if username.is_empty() {
        bail!("Instagram returned no profile; is this a Business or Creator account?");
    }
    let mut account = Account {
        name: format!("@{username}"),
        url: format!("https://www.instagram.com/{username}/"),
        followers: num(&me["followers_count"]),
        following: num(&me["follows_count"]),
        items: num(&me["media_count"]),
        ..Default::default()
    };

    let mut media: Vec<Value> = Vec::new();
    let mut v = h.get(
        &format!("{GRAPH}/{VERSION}/me/media"),
        &[
            (
                "fields",
                "id,caption,media_type,media_product_type,permalink,timestamp,like_count,comments_count",
            ),
            ("limit", "50"),
            ("access_token", token),
        ],
        None,
    )?;
    loop {
        if let Some(a) = v["data"].as_array() {
            media.extend(a.iter().cloned());
        }
        if media.len() >= max {
            break;
        }
        let Some(after) = v["paging"]["cursors"]["after"].as_str().map(String::from) else {
            break;
        };
        if v["paging"]["next"].as_str().is_none() {
            break;
        }
        v = h.get(
            &format!("{GRAPH}/{VERSION}/me/media"),
            &[
                (
                    "fields",
                    "id,caption,media_type,media_product_type,permalink,timestamp,like_count,comments_count",
                ),
                ("limit", "50"),
                ("after", &after),
                ("access_token", token),
            ],
            None,
        )?;
    }
    media.truncate(max);

    let mut videos = Vec::with_capacity(media.len());
    let mut failed = 0;
    let (mut views_sum, mut likes_sum, mut any_views) = (0u64, 0u64, false);
    for m in &media {
        let id = m["id"].as_str().unwrap_or("");
        let product = m["media_product_type"].as_str().unwrap_or("FEED");
        let mtype = m["media_type"].as_str().unwrap_or("");
        let mut vid = Video {
            title: super::clean_title(m["caption"].as_str().unwrap_or("")),
            url: m["permalink"].as_str().unwrap_or("").to_string(),
            date: m["timestamp"]
                .as_str()
                .unwrap_or("")
                .chars()
                .take(10)
                .collect(),
            kind: kind(product, mtype).into(),
            likes: num(&m["like_count"]),
            comments: num(&m["comments_count"]),
            ..Default::default()
        };
        if let Some(ms) = metrics(product, mtype) {
            match h.get(
                &format!("{GRAPH}/{VERSION}/{id}/insights"),
                &[("metric", ms), ("access_token", token)],
                None,
            ) {
                Ok(ins) => apply_insights(&mut vid, &ins),
                Err(_) => failed += 1,
            }
        }
        if let Some(v) = vid.views {
            views_sum += v;
            any_views = true;
        }
        likes_sum += vid.likes.unwrap_or(0);
        if !vid.url.is_empty() {
            videos.push(vid);
        }
    }
    if failed > 0 {
        notes.push(format!("insights unavailable for {failed} posts"));
    }
    account.total_views = any_views.then_some(views_sum);
    account.total_likes = Some(likes_sum);
    Ok(Snapshot {
        platform: Platform::Instagram,
        account,
        videos,
        notes,
    })
}

fn apply_insights(v: &mut Video, ins: &Value) {
    for m in ins["data"].as_array().into_iter().flatten() {
        let val = if m["values"].is_array() {
            &m["values"][0]["value"]
        } else {
            &m["total_value"]["value"]
        };
        match m["name"].as_str().unwrap_or("") {
            "views" => v.views = num(val),
            "reach" => v.reach = num(val),
            "saved" => v.saves = num(val),
            "shares" => v.shares = num(val),
            // Milliseconds.
            "ig_reels_avg_watch_time" => {
                v.avg_watch_s = float(val).map(|ms| (ms / 100.0).round() / 10.0)
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn reads_insights() {
        let mut v = Video::default();
        apply_insights(
            &mut v,
            &json!({"data":[
                {"name":"views","values":[{"value":1200}]},
                {"name":"reach","values":[{"value":900}]},
                {"name":"saved","total_value":{"value":7}},
                {"name":"ig_reels_avg_watch_time","values":[{"value":6450}]}
            ]}),
        );
        assert_eq!(v.views, Some(1200));
        assert_eq!(v.reach, Some(900));
        assert_eq!(v.saves, Some(7));
        assert_eq!(v.avg_watch_s, Some(6.5));
    }

    #[test]
    fn picks_metrics_per_media() {
        assert!(
            metrics("REELS", "VIDEO")
                .unwrap()
                .contains("ig_reels_avg_watch_time")
        );
        assert_eq!(metrics("STORY", "IMAGE"), None);
        assert_eq!(
            metrics("FEED", "CAROUSEL_ALBUM"),
            Some("views,reach,saved,shares")
        );
        assert_eq!(kind("REELS", "VIDEO"), "Reel");
    }
}
