//! YouTube Data API v3 (channel + video counts) and YouTube Analytics API v2
//! (average view duration, shares, Shorts vs. long videos).
//!
//! Quota: about 1 + items/50 × 2 units of the 10 000 free daily units per run.

use super::http::{Http, float, num, with_query};
use super::{Account, Creds, Platform, Snapshot, Token, Video};
use anyhow::{Result, anyhow, bail};
use serde_json::Value;
use std::collections::HashMap;

const AUTH: &str = "https://accounts.google.com/o/oauth2/v2/auth";
const TOKEN: &str = "https://oauth2.googleapis.com/token";
const API: &str = "https://www.googleapis.com/youtube/v3";
const ANALYTICS: &str = "https://youtubeanalytics.googleapis.com/v2/reports";
const SCOPES: &str = "https://www.googleapis.com/auth/youtube.readonly https://www.googleapis.com/auth/yt-analytics.readonly";

pub fn authorize_url(c: &Creds, redirect: &str, state: &str) -> String {
    with_query(
        AUTH,
        &[
            ("client_id", &c.id),
            ("redirect_uri", redirect),
            ("response_type", "code"),
            ("scope", SCOPES),
            ("access_type", "offline"),
            // Always hand out a refresh token, also on a second connect.
            ("prompt", "consent"),
            ("include_granted_scopes", "true"),
            ("state", state),
        ],
    )
}

fn token_from(v: &Value) -> Result<Token> {
    let access = v["access_token"]
        .as_str()
        .ok_or_else(|| anyhow!("Google gave no access token"))?;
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
            ("code", code),
            ("client_id", &c.id),
            ("client_secret", &c.secret),
            ("redirect_uri", redirect),
            ("grant_type", "authorization_code"),
        ],
    )?;
    let mut t = token_from(&v)?;
    if t.refresh.is_none() {
        bail!(
            "Google gave no refresh token; remove MindCrab's access in your Google account and connect again"
        );
    }
    if let Ok(ch) = h.get(
        &format!("{API}/channels"),
        &[("part", "snippet"), ("mine", "true")],
        Some(&t.access),
    ) {
        t.account = ch["items"][0]["snippet"]["title"]
            .as_str()
            .map(String::from);
    }
    Ok(t)
}

pub fn refresh(h: &Http, c: &Creds, refresh_token: &str) -> Result<Token> {
    let v = h
        .post_form(
            TOKEN,
            &[
                ("client_id", &c.id),
                ("client_secret", &c.secret),
                ("refresh_token", refresh_token),
                ("grant_type", "refresh_token"),
            ],
        )
        .map_err(|e| anyhow!("refreshing the YouTube token failed ({e:#}); connect again"))?;
    token_from(&v)
}

/// `PT1H2M3S` → 3723 seconds.
pub fn iso_duration(s: &str) -> Option<f64> {
    let rest = s.strip_prefix('P')?;
    let (days, time) = match rest.split_once('T') {
        Some((d, t)) => (d, t),
        None => (rest, ""),
    };
    let mut total = 0.0;
    let mut n = String::new();
    for (part, units) in [
        (days, &[('D', 86400.0), ('W', 604800.0)][..]),
        (time, &[('H', 3600.0), ('M', 60.0), ('S', 1.0)][..]),
    ] {
        for ch in part.chars() {
            if ch.is_ascii_digit() || ch == '.' {
                n.push(ch);
            } else {
                let mult = units.iter().find(|(u, _)| *u == ch)?.1;
                total += n.parse::<f64>().ok()? * mult;
                n.clear();
            }
        }
    }
    Some(total)
}

pub fn fetch(h: &Http, token: &str, max: usize) -> Result<Snapshot> {
    let mut notes = Vec::new();
    let ch = h.get(
        &format!("{API}/channels"),
        &[
            ("part", "snippet,statistics,contentDetails"),
            ("mine", "true"),
        ],
        Some(token),
    )?;
    let c = &ch["items"][0];
    if c.is_null() {
        bail!("this Google account has no YouTube channel");
    }
    let custom = c["snippet"]["customUrl"].as_str().unwrap_or("");
    let account = Account {
        name: c["snippet"]["title"].as_str().unwrap_or("").to_string(),
        url: if custom.is_empty() {
            format!(
                "https://www.youtube.com/channel/{}",
                c["id"].as_str().unwrap_or("")
            )
        } else {
            format!("https://www.youtube.com/{custom}")
        },
        followers: num(&c["statistics"]["subscriberCount"]),
        following: None,
        total_views: num(&c["statistics"]["viewCount"]),
        total_likes: None,
        items: num(&c["statistics"]["videoCount"]),
    };
    let uploads = c["contentDetails"]["relatedPlaylists"]["uploads"]
        .as_str()
        .unwrap_or("")
        .to_string();

    // Video ids, newest first.
    let mut ids: Vec<String> = Vec::new();
    let mut page = String::new();
    while !uploads.is_empty() && ids.len() < max {
        let mut q = vec![
            ("part", "contentDetails"),
            ("playlistId", uploads.as_str()),
            ("maxResults", "50"),
        ];
        if !page.is_empty() {
            q.push(("pageToken", page.as_str()));
        }
        let v = h.get(&format!("{API}/playlistItems"), &q, Some(token))?;
        for it in v["items"].as_array().into_iter().flatten() {
            if let Some(id) = it["contentDetails"]["videoId"].as_str() {
                ids.push(id.to_string());
            }
        }
        match v["nextPageToken"].as_str() {
            Some(p) if !p.is_empty() => page = p.to_string(),
            _ => break,
        }
    }
    ids.truncate(max);

    let mut videos = Vec::with_capacity(ids.len());
    for chunk in ids.chunks(50) {
        let joined = chunk.join(",");
        let v = h.get(
            &format!("{API}/videos"),
            &[
                ("part", "snippet,statistics,contentDetails"),
                ("id", &joined),
                ("maxResults", "50"),
            ],
            Some(token),
        )?;
        for it in v["items"].as_array().into_iter().flatten() {
            let id = it["id"].as_str().unwrap_or("");
            let dur = it["contentDetails"]["duration"]
                .as_str()
                .and_then(iso_duration);
            videos.push((
                id.to_string(),
                Video {
                    title: super::clean_title(it["snippet"]["title"].as_str().unwrap_or("")),
                    url: format!("https://youtu.be/{id}"),
                    date: it["snippet"]["publishedAt"]
                        .as_str()
                        .unwrap_or("")
                        .chars()
                        .take(10)
                        .collect(),
                    kind: if dur.is_some_and(|d| d <= 180.0) {
                        "Short"
                    } else {
                        "Video"
                    }
                    .into(),
                    duration_s: dur,
                    views: num(&it["statistics"]["viewCount"]),
                    likes: num(&it["statistics"]["likeCount"]),
                    comments: num(&it["statistics"]["commentCount"]),
                    ..Default::default()
                },
            ));
        }
    }

    // Analytics: lifetime per-video watch time, shares and the Shorts flag. Optional:
    // a token without the analytics scope still gets the Data API numbers.
    match analytics(h, token) {
        Ok(map) => {
            for (id, v) in &mut videos {
                if let Some(a) = map.get(id) {
                    v.avg_watch_s = a.avg;
                    v.shares = a.shares;
                    if let Some(k) = &a.kind {
                        v.kind = k.clone();
                    }
                }
            }
        }
        Err(e) => notes.push(format!("analytics skipped: {e:#}")),
    }

    Ok(Snapshot {
        platform: Platform::YouTube,
        account,
        videos: videos.into_iter().map(|(_, v)| v).collect(),
        notes,
    })
}

struct Stats {
    avg: Option<f64>,
    shares: Option<u64>,
    kind: Option<String>,
}

fn analytics(h: &Http, token: &str) -> Result<HashMap<String, Stats>> {
    let today = super::today();
    let v = h.get(
        ANALYTICS,
        &[
            ("ids", "channel==MINE"),
            ("startDate", "2005-04-23"),
            ("endDate", &today),
            ("metrics", "views,averageViewDuration,shares"),
            ("dimensions", "video,creatorContentType"),
            ("sort", "-views"),
            ("maxResults", "200"),
        ],
        Some(token),
    )?;
    let cols: Vec<&str> = v["columnHeaders"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|c| c["name"].as_str())
        .collect();
    let at = |n: &str| cols.iter().position(|c| *c == n);
    let (Some(iv), Some(ia), Some(is)) = (at("video"), at("averageViewDuration"), at("shares"))
    else {
        bail!("unexpected analytics columns");
    };
    let ik = at("creatorContentType");
    let mut out = HashMap::new();
    for r in v["rows"].as_array().into_iter().flatten() {
        let Some(id) = r[iv].as_str() else { continue };
        let kind = ik.and_then(|i| r[i].as_str()).and_then(|k| match k {
            "SHORTS" | "shorts" => Some("Short".to_string()),
            "VIDEO_ON_DEMAND" | "videoOnDemand" => Some("Video".to_string()),
            "LIVE_STREAM" | "liveStream" => Some("Canlı".to_string()),
            _ => None,
        });
        // A video can appear once per content type; keep the one with a known kind.
        let e = out.entry(id.to_string()).or_insert(Stats {
            avg: None,
            shares: None,
            kind: None,
        });
        e.avg = float(&r[ia]).or(e.avg);
        e.shares = Some(e.shares.unwrap_or(0) + num(&r[is]).unwrap_or(0));
        if kind.is_some() {
            e.kind = kind;
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_iso_durations() {
        assert_eq!(iso_duration("PT59S"), Some(59.0));
        assert_eq!(iso_duration("PT1M5S"), Some(65.0));
        assert_eq!(iso_duration("PT1H2M3S"), Some(3723.0));
        assert_eq!(iso_duration("P1DT1S"), Some(86401.0));
        assert_eq!(iso_duration("P0D"), Some(0.0));
        assert_eq!(iso_duration("1M"), None);
    }

    #[test]
    fn consent_url_asks_offline_access() {
        let c = Creds {
            id: "id.apps".into(),
            secret: "s".into(),
        };
        let u = authorize_url(&c, "https://n.example/social/callback/youtube", "st");
        assert!(u.starts_with(AUTH));
        assert!(u.contains("access_type=offline"));
        assert!(u.contains("redirect_uri=https%3A%2F%2Fn.example%2Fsocial%2Fcallback%2Fyoutube"));
        assert!(u.contains("yt-analytics.readonly"));
    }
}
