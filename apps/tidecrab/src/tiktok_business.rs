//! TikTok API for Business, Accounts API (business-api.tiktok.com): what TikTok
//! Studio shows that the public Display API does not: watch time, average watch
//! time, full-watch rate, retention, traffic sources, audience and daily numbers.
//!
//! Needs a TikTok Business (or Creator) account and an app in the TikTok API for
//! Business portal with the "TikTok Accounts" permission (see docs/tidecrab.md).
//! The portal's own reference pages could not be read in full while writing this
//! module, so every list field is read defensively and missing fields are skipped.

use super::http::{Http, float, num};
use super::{
    Account, Creds, Day, Options, Platform, Retention, Slice, Snapshot, Table, Token, Video,
};
use anyhow::{Result, anyhow, bail};
use serde_json::{Value, json};
use std::collections::HashMap;

const API: &str = "https://business-api.tiktok.com/open_api/v1.3";

/// The portal's authorization URL with our redirect and state put in.
pub fn authorize_url(portal: &str, redirect: &str, state: &str) -> Result<String> {
    // A #fragment would swallow what we append.
    let portal = portal.trim().split('#').next().unwrap_or("");
    if !portal.starts_with("https://") {
        bail!(
            "TIDECRAB_TTB_AUTH_URL must be the https authorization URL from the TikTok for Business portal"
        );
    }
    let (base, query) = portal.split_once('?').unwrap_or((portal, ""));
    let mut parts: Vec<String> = query
        .split('&')
        .filter(|p| !p.is_empty())
        .filter(|p| {
            let k = p.split('=').next().unwrap_or("");
            k != "state" && k != "redirect_uri"
        })
        .map(String::from)
        .collect();
    parts.push(format!("redirect_uri={}", super::http::enc(redirect)));
    parts.push(format!("state={}", super::http::enc(state)));
    Ok(format!("{base}?{}", parts.join("&")))
}

/// API for Business answers 200 with `code != 0` on failures.
fn ok(v: Value) -> Result<Value> {
    match v["code"].as_i64() {
        Some(0) | None if !v["data"].is_null() => Ok(v),
        _ => bail!(
            "TikTok Business: {} {}",
            v["code"],
            super::http::scrub(v["message"].as_str().unwrap_or("unknown error"))
        ),
    }
}

fn token_from(v: &Value) -> Result<Token> {
    let d = &v["data"];
    let access = d["access_token"]
        .as_str()
        .ok_or_else(|| anyhow!("TikTok Business gave no access token"))?;
    let mut t = Token::new(
        access.into(),
        d["refresh_token"].as_str().map(String::from),
        d["expires_in"].as_i64(),
    );
    t.user = d["open_id"].as_str().map(String::from);
    Ok(t)
}

pub fn exchange(h: &Http, c: &Creds, code: &str, redirect: &str) -> Result<Token> {
    let v = ok(h.post_json_plain(
        &format!("{API}/tt_user/oauth2/token/"),
        &json!({
            "client_id": c.id,
            "client_secret": c.secret,
            "grant_type": "authorization_code",
            "auth_code": code,
            "redirect_uri": redirect,
        }),
    )?)?;
    let mut t = token_from(&v)?;
    if t.user.is_none() {
        bail!("TikTok Business gave no account id (open_id)");
    }
    if let Ok(a) = account(
        h,
        &t.access,
        t.user.as_deref().unwrap_or(""),
        false,
        &mut Vec::new(),
    ) {
        t.account = a["username"]
            .as_str()
            .filter(|s| !s.is_empty())
            .map(|s| format!("@{s}"))
            .or_else(|| a["display_name"].as_str().map(String::from));
    }
    Ok(t)
}

pub fn refresh(h: &Http, c: &Creds, refresh_token: &str) -> Result<Token> {
    let v = h
        .post_json_plain(
            &format!("{API}/tt_user/oauth2/refresh_token/"),
            &json!({
                "client_id": c.id,
                "client_secret": c.secret,
                "grant_type": "refresh_token",
                "refresh_token": refresh_token,
            }),
        )
        .and_then(ok)
        .map_err(|e| {
            anyhow!("refreshing the TikTok Business token failed ({e:#}); connect again")
        })?;
    // Both tokens rotate: the caller stores the new pair.
    token_from(&v)
}

fn get(h: &Http, token: &str, path: &str, q: &[(&str, &str)]) -> Result<Value> {
    ok(h.get_with(&format!("{API}{path}"), q, &[("Access-Token", token)])?)
}

fn fields(list: &[&str]) -> String {
    serde_json::to_string(list).unwrap_or_default()
}

const ACCOUNT_BASIC: &[&str] = &[
    "username",
    "display_name",
    "followers_count",
    "video_views",
    "profile_views",
    "likes",
    "comments",
    "shares",
];
const ACCOUNT_FULL: &[&str] = &[
    "username",
    "display_name",
    "followers_count",
    "video_views",
    "unique_video_views",
    "profile_views",
    "likes",
    "comments",
    "shares",
    "daily_new_followers",
    "daily_lost_followers",
    "audience_countries",
    "audience_genders",
    "audience_ages",
];

/// `business/get`: profile, daily metrics for the last 28 days and audience.
fn account(h: &Http, token: &str, id: &str, full: bool, notes: &mut Vec<String>) -> Result<Value> {
    let (from, to) = (days_ago(28), days_ago(1));
    let q = |f: &[&str]| {
        get(
            h,
            token,
            "/business/get/",
            &[
                ("business_id", id),
                ("fields", &fields(f)),
                ("start_date", &from),
                ("end_date", &to),
            ],
        )
    };
    let mut v = if full {
        match q(ACCOUNT_FULL) {
            Ok(v) => v,
            Err(e) => {
                notes.push(format!(
                    "account audience and daily followers skipped (is user.insights granted?): {e:#}"
                ));
                q(ACCOUNT_BASIC)?
            }
        }
    } else {
        q(ACCOUNT_BASIC)?
    };
    Ok(v["data"].take())
}

fn days_ago(n: i64) -> String {
    (chrono::Utc::now() - chrono::Duration::days(n))
        .format("%Y-%m-%d")
        .to_string()
}

const VIDEO_BASIC: &[&str] = &[
    "item_id",
    "create_time",
    "share_url",
    "caption",
    "video_duration",
    "video_views",
    "likes",
    "comments",
    "shares",
];
/// The insight fields TikTok documents most plainly: asked for when the full
/// list is refused, so one unknown field name doesn't cost every insight.
const VIDEO_MID: &[&str] = &[
    "item_id",
    "create_time",
    "share_url",
    "caption",
    "video_duration",
    "video_views",
    "likes",
    "comments",
    "shares",
    "reach",
    "total_time_watched",
    "average_time_watched",
    "full_video_watched_rate",
    "impression_sources",
    "audience_countries",
    "video_view_retention",
];
const VIDEO_FULL: &[&str] = &[
    "item_id",
    "create_time",
    "share_url",
    "caption",
    "video_duration",
    "video_views",
    "likes",
    "comments",
    "shares",
    "favorites",
    "reach",
    "total_time_watched",
    "average_time_watched",
    "full_video_watched_rate",
    "new_followers",
    "profile_views",
    "impression_sources",
    "audience_countries",
    "audience_genders",
    "video_view_retention",
];

/// `(label, percent)` pairs from a list like `[{"country":"TR","percentage":0.4}]`.
/// Fractions (all ≤ 1) are turned into percents.
pub fn pairs(v: &Value) -> Vec<(String, f64)> {
    let mut out: Vec<(String, f64)> = v
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|it| {
            let o = it.as_object()?;
            let label = o
                .iter()
                .find(|(k, v)| v.is_string() && !k.contains("percent") && k.as_str() != "value")
                .and_then(|(_, v)| v.as_str())?
                .to_string();
            let val = ["percentage", "percent", "value", "rate"]
                .iter()
                .find_map(|k| o.get(*k).and_then(float))
                .or_else(|| o.values().find_map(|v| v.as_f64()))?;
            Some((label, val))
        })
        .collect();
    if !out.is_empty() && out.iter().all(|(_, p)| *p <= 1.0) {
        for p in &mut out {
            p.1 *= 100.0;
        }
    }
    out
}

/// A rate that may come as 0.37 or 37.
fn pct(v: &Value) -> Option<f64> {
    float(v).map(|x| if x <= 1.0 { x * 100.0 } else { x })
}

const SOURCES: &[(&str, &str)] = &[
    ("For You", "Sana Özel"),
    ("For you", "Sana Özel"),
    ("Follow", "Takip edilenler"),
    ("Following", "Takip edilenler"),
    ("Personal Profile", "Profil"),
    ("Profile", "Profil"),
    ("Search", "Arama"),
    ("Sound", "Ses sayfası"),
    ("Hashtag", "Hashtag"),
];

fn source_name(s: &str) -> String {
    SOURCES
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case(s))
        .map(|(_, v)| v.to_string())
        .unwrap_or_else(|| s.to_string())
}

/// Retention points `[{"second":"3","percentage":0.6}]` sampled at 0 %, 10 % … 100 %.
fn retention_points(v: &Value, duration: Option<f64>) -> Vec<Option<f64>> {
    let curve: Vec<(f64, f64)> = v
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|p| {
            let t = ["second", "time", "seconds"]
                .iter()
                .find_map(|k| float(&p[*k]))?;
            let r = ["percentage", "percent", "value", "rate"]
                .iter()
                .find_map(|k| float(&p[*k]))?;
            Some((t, r))
        })
        .collect();
    let Some(dur) = duration
        .filter(|d| *d > 0.0)
        .or_else(|| curve.iter().map(|c| c.0).reduce(f64::max))
    else {
        return Vec::new();
    };
    if curve.is_empty() {
        return Vec::new();
    }
    let fraction = curve.iter().all(|c| c.1 <= 1.0);
    (0..=10)
        .map(|i| {
            let at = dur * i as f64 / 10.0;
            curve
                .iter()
                .min_by(|a, b| (a.0 - at).abs().total_cmp(&(b.0 - at).abs()))
                .filter(|c| (c.0 - at).abs() <= dur * 0.1 + 1.0)
                .map(|c| if fraction { c.1 * 100.0 } else { c.1 })
        })
        .collect()
}

pub fn fetch(h: &Http, token: &str, id: &str, o: &Options) -> Result<Snapshot> {
    if id.is_empty() {
        bail!("TikTok Business account id is missing; connect again");
    }
    let mut notes = Vec::new();
    let mut a = account(h, token, id, true, &mut notes)?;
    let username = a["username"].as_str().unwrap_or("").to_string();
    // Daily rows: `metrics` (documented) or `daily` (older shape).
    let daily: Vec<Value> = match a["metrics"].take() {
        Value::Array(d) => d,
        _ => match a["daily"].take() {
            Value::Array(d) => d,
            _ => Vec::new(),
        },
    };
    let pick = |k: &str| {
        // A top-level value, else the newest daily one.
        num(&a[k]).or_else(|| daily.iter().rev().find_map(|d| num(&d[k])))
    };
    let mut account = Account {
        name: if username.is_empty() {
            a["display_name"].as_str().unwrap_or("").to_string()
        } else {
            format!("@{username}")
        },
        url: if username.is_empty() {
            String::new()
        } else {
            format!("https://www.tiktok.com/@{username}")
        },
        followers: pick("followers_count"),
        ..Default::default()
    };
    let sum = |k: &str| -> Option<u64> {
        let xs: Vec<u64> = daily.iter().filter_map(|d| num(&d[k])).collect();
        (!xs.is_empty()).then(|| xs.iter().sum())
    };
    account.recent.views = sum("video_views");
    account.recent.profile_views = sum("profile_views");
    account.recent.new_followers = sum("daily_new_followers");
    account.recent.lost_followers = sum("daily_lost_followers");
    let mut snap_days = Vec::new();
    for d in &daily {
        let date: String = d["date"].as_str().unwrap_or("").chars().take(10).collect();
        if date.is_empty() {
            continue;
        }
        snap_days.push(Day {
            date,
            views: num(&d["video_views"]),
            followers: num(&d["followers_count"]),
            new_followers: num(&d["daily_new_followers"]),
            lost_followers: num(&d["daily_lost_followers"]),
            profile_views: num(&d["profile_views"]),
            reach: num(&d["unique_video_views"]),
            likes: num(&d["likes"]),
            comments: num(&d["comments"]),
            shares: num(&d["shares"]),
            ..Default::default()
        });
    }

    if !daily.is_empty() && snap_days.is_empty() {
        notes.push("TikTok gave daily numbers without dates; daily rows skipped".into());
    }

    // Account audience (newest day that has it).
    let audience = |k: &str| -> Vec<(String, f64)> {
        let top = pairs(&a[k]);
        if !top.is_empty() {
            return top;
        }
        daily
            .iter()
            .rev()
            .map(|d| pairs(&d[k]))
            .find(|p| !p.is_empty())
            .unwrap_or_default()
    };
    let mut breakdowns = Vec::new();
    let mut have_audience = false;
    for (k, kind) in [
        ("audience_countries", "Ülke"),
        ("audience_genders", "Cinsiyet"),
        ("audience_ages", "Yaş"),
    ] {
        for (value, share) in audience(k) {
            have_audience = true;
            breakdowns.push((
                Table::Audience,
                Slice {
                    kind: kind.into(),
                    value: gender_name(&value),
                    share: Some(share),
                    ..Default::default()
                },
            ));
        }
    }

    // Videos.
    let mut videos = Vec::new();
    let mut retention = Vec::new();
    let mut sources: HashMap<String, f64> = HashMap::new();
    let mut video_audience: HashMap<(String, String), f64> = HashMap::new();
    let mut source_views = 0f64;
    let mut cursor: Option<String> = None;
    let tiers = [VIDEO_FULL, VIDEO_MID, VIDEO_BASIC];
    let mut tier = 0;
    let mut pages = 0;
    loop {
        pages += 1;
        // 20 a page: 60 pages cover the 1000-item maximum; more means a loop.
        if pages > 60 {
            notes.push("video list stopped after 60 pages".into());
            break;
        }
        let list = fields(tiers[tier]);
        let mut q = vec![
            ("business_id", id),
            ("fields", list.as_str()),
            ("max_count", "20"),
        ];
        if let Some(c) = &cursor {
            q.push(("cursor", c.as_str()));
        }
        let v = match get(h, token, "/business/video/list/", &q) {
            Ok(v) => v,
            Err(e) if tier < 2 && videos.is_empty() => {
                tier += 1;
                if tier == 2 {
                    notes.push(format!(
                        "video insights skipped (is video.insights granted?): {e:#}"
                    ));
                }
                pages -= 1;
                continue;
            }
            Err(e) => return Err(e),
        };
        let d = &v["data"];
        for it in d["videos"].as_array().into_iter().flatten() {
            let item = it["item_id"]
                .as_str()
                .map(String::from)
                .or_else(|| it["item_id"].as_u64().map(|n| n.to_string()))
                .unwrap_or_default();
            let date = it["create_time"]
                .as_i64()
                .or_else(|| it["create_time"].as_str().and_then(|s| s.parse().ok()))
                .and_then(|t| chrono::DateTime::from_timestamp(t, 0))
                .map(|d| {
                    d.with_timezone(&chrono::Local)
                        .format("%Y-%m-%d")
                        .to_string()
                })
                .unwrap_or_default();
            // The same link the public API module writes, so switching APIs
            // updates rows instead of adding a second one per video.
            let url = if username.is_empty() || item.is_empty() {
                it["share_url"].as_str().unwrap_or("").to_string()
            } else {
                format!("https://www.tiktok.com/@{username}/video/{item}")
            };
            let duration = float(&it["video_duration"]);
            let views = num(&it["video_views"]);
            let vid = Video {
                id: item,
                title: super::clean_title(it["caption"].as_str().unwrap_or("")),
                url: url.split('?').next().unwrap_or(&url).to_string(),
                date,
                kind: "TikTok".into(),
                duration_s: duration,
                views,
                likes: num(&it["likes"]),
                comments: num(&it["comments"]),
                shares: num(&it["shares"]),
                saves: num(&it["favorites"]),
                reach: num(&it["reach"]),
                avg_watch_s: float(&it["average_time_watched"]),
                minutes: float(&it["total_time_watched"]).map(|s| s / 60.0),
                full_pct: pct(&it["full_video_watched_rate"]),
                new_followers: num(&it["new_followers"]),
                profile_visits: num(&it["profile_views"]),
                ..Default::default()
            };
            let w = views.unwrap_or(0) as f64;
            let src = pairs(&it["impression_sources"]);
            if !src.is_empty() && w > 0.0 {
                source_views += w;
                for (k, p) in src {
                    *sources.entry(source_name(&k)).or_default() += p * w;
                }
            }
            if !have_audience && w > 0.0 {
                for (k, kind) in [
                    ("audience_countries", "Ülke"),
                    ("audience_genders", "Cinsiyet"),
                ] {
                    for (val, p) in pairs(&it[k]) {
                        *video_audience
                            .entry((kind.to_string(), gender_name(&val)))
                            .or_default() += p * w;
                    }
                }
            }
            if retention.len() < o.retention {
                let points = retention_points(&it["video_view_retention"], duration);
                if points.iter().any(|p| p.is_some()) {
                    retention.push(Retention {
                        title: vid.title.clone(),
                        url: vid.url.clone(),
                        date: vid.date.clone(),
                        points,
                        relative: None,
                    });
                }
            }
            videos.push(vid);
            if videos.len() >= o.max {
                break;
            }
        }
        if videos.len() >= o.max || !d["has_more"].as_bool().unwrap_or(false) {
            break;
        }
        let next = d["cursor"]
            .as_str()
            .map(String::from)
            .or_else(|| d["cursor"].as_i64().map(|n| n.to_string()));
        match next {
            Some(c) if Some(&c) != cursor.as_ref() => cursor = Some(c),
            _ => break,
        }
    }

    if source_views > 0.0 {
        let mut s: Vec<(String, f64)> = sources.into_iter().collect();
        s.sort_by(|a, b| b.1.total_cmp(&a.1));
        for (value, weighted) in s {
            breakdowns.push((
                Table::Traffic,
                Slice {
                    kind: "Trafik kaynağı".into(),
                    value,
                    share: Some(weighted / source_views),
                    ..Default::default()
                },
            ));
        }
    }
    if !video_audience.is_empty() {
        let mut totals: HashMap<String, f64> = HashMap::new();
        for ((kind, _), x) in &video_audience {
            *totals.entry(kind.clone()).or_default() += x;
        }
        let mut va: Vec<((String, String), f64)> = video_audience.into_iter().collect();
        va.sort_by(|a, b| b.1.total_cmp(&a.1));
        for ((kind, value), x) in va {
            let t = totals.get(&kind).copied().unwrap_or(0.0);
            breakdowns.push((
                Table::Audience,
                Slice {
                    kind,
                    value,
                    share: (t > 0.0).then_some(x * 100.0 / t),
                    ..Default::default()
                },
            ));
        }
    }

    account.items = Some(videos.len() as u64);
    account.total_views = Some(videos.iter().filter_map(|v| v.views).sum());
    account.total_likes = Some(videos.iter().filter_map(|v| v.likes).sum());
    let mut snap = Snapshot::new(Platform::TikTokBusiness, account);
    snap.videos = videos;
    snap.days = snap_days;
    snap.breakdowns = breakdowns;
    snap.retention = retention;
    snap.notes = notes;
    Ok(snap)
}

fn gender_name(s: &str) -> String {
    match s.to_ascii_lowercase().as_str() {
        "female" | "f" => "Kadın".into(),
        "male" | "m" => "Erkek".into(),
        "other" | "others" => "Diğer".into(),
        "unknown" => "Bilinmiyor".into(),
        _ => s.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn authorize_url_replaces_state_and_redirect() {
        let u = authorize_url(
            "https://www.tiktok.com/v2/auth/authorize?client_key=abc&scope=user.info.basic&redirect_uri=x&state=old",
            "https://n.example/callback/tiktok-business",
            "st",
        )
        .unwrap();
        assert!(u.contains("client_key=abc"));
        assert!(!u.contains("state=old"));
        assert!(u.ends_with("&state=st"));
        assert!(u.contains("redirect_uri=https%3A%2F%2Fn.example%2Fcallback%2Ftiktok-business"));
        assert!(authorize_url("http://x", "r", "s").is_err());
    }

    #[test]
    fn reads_lists_and_rates() {
        let p =
            pairs(&json!([{"country":"TR","percentage":0.6},{"country":"DE","percentage":0.4}]));
        assert_eq!(p, vec![("TR".into(), 60.0), ("DE".into(), 40.0)]);
        let p = pairs(&json!([{"impression_source":"For You","percentage":72.5}]));
        assert_eq!(p, vec![("For You".into(), 72.5)]);
        assert_eq!(pct(&json!(0.25)), Some(25.0));
        assert_eq!(pct(&json!(25)), Some(25.0));
        assert_eq!(source_name("For You"), "Sana Özel");
        assert_eq!(gender_name("Female"), "Kadın");
    }

    #[test]
    fn samples_retention() {
        let curve = json!([{"second":"0","percentage":1.0},{"second":"5","percentage":0.5},{"second":"10","percentage":0.2}]);
        let p = retention_points(&curve, Some(10.0));
        assert_eq!(p.len(), 11);
        assert_eq!(p[0], Some(100.0));
        assert_eq!(p[5], Some(50.0));
        assert_eq!(p[10], Some(20.0));
    }

    #[test]
    fn errors_in_200_bodies_are_errors() {
        assert!(ok(json!({"code":0,"message":"OK","data":{}})).is_ok());
        assert!(ok(json!({"code":40001,"message":"no permission","data":{}})).is_err());
    }
}
