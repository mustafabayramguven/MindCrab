//! YouTube Data API v3 (channel + video counts) and YouTube Analytics API v2
//! (average view duration, shares, Shorts vs. long videos).
//!
//! Quota: about 1 + items/50 × 2 units of the 10 000 free daily units per run.

use super::http::{Http, float, is_id, num, with_query};
use super::{
    Account, Creds, Day, Options, Platform, Retention, Slice, Snapshot, Table, Token, Video,
};
use anyhow::{Result, anyhow, bail};
use serde_json::Value;
use std::collections::HashMap;

const AUTH: &str = "https://accounts.google.com/o/oauth2/v2/auth";
const TOKEN: &str = "https://oauth2.googleapis.com/token";
const API: &str = "https://www.googleapis.com/youtube/v3";
const ANALYTICS: &str = "https://youtubeanalytics.googleapis.com/v2/reports";
const SCOPES: &str = "https://www.googleapis.com/auth/youtube.readonly https://www.googleapis.com/auth/yt-analytics.readonly";
/// Revenue and ad metrics; only for channels in the YouTube Partner Program.
const MONETARY: &str = "https://www.googleapis.com/auth/yt-analytics-monetary.readonly";

/// PKCE (S256): the challenge for a verifier.
fn challenge(verifier: &str) -> String {
    use base64::Engine as _;
    use sha2::{Digest, Sha256};
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(Sha256::digest(verifier))
}

pub fn authorize_url(
    c: &Creds,
    redirect: &str,
    state: &str,
    verifier: &str,
    revenue: bool,
) -> String {
    let scopes = if revenue {
        format!("{SCOPES} {MONETARY}")
    } else {
        SCOPES.to_string()
    };
    with_query(
        AUTH,
        &[
            ("client_id", &c.id),
            ("redirect_uri", redirect),
            ("response_type", "code"),
            ("scope", &scopes),
            ("access_type", "offline"),
            // Always hand out a refresh token, also on a second connect.
            ("prompt", "consent"),
            ("include_granted_scopes", "true"),
            ("state", state),
            ("code_challenge", &challenge(verifier)),
            ("code_challenge_method", "S256"),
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

pub fn exchange(h: &Http, c: &Creds, code: &str, redirect: &str, verifier: &str) -> Result<Token> {
    let v = h.post_form(
        TOKEN,
        &[
            ("code", code),
            ("code_verifier", verifier),
            ("client_id", &c.id),
            ("client_secret", &c.secret),
            ("redirect_uri", redirect),
            ("grant_type", "authorization_code"),
        ],
    )?;
    let mut t = token_from(&v)?;
    if t.refresh.is_none() {
        bail!(
            "Google gave no refresh token; remove TideCrab's access in your Google account and connect again"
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

pub fn fetch(h: &Http, token: &str, o: &Options) -> Result<Snapshot> {
    let max = o.max;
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
        ..Default::default()
    };
    let uploads = c["contentDetails"]["relatedPlaylists"]["uploads"]
        .as_str()
        .unwrap_or("")
        .to_string();

    // Video ids, newest first.
    let mut ids: Vec<String> = Vec::new();
    let mut page = String::new();
    // 50 a page: 20 pages cover the 1000-item maximum; more means a loop.
    for _ in 0..40 {
        if uploads.is_empty() || ids.len() >= max {
            break;
        }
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
            if let Some(id) = it["contentDetails"]["videoId"]
                .as_str()
                .filter(|i| is_id(i))
            {
                ids.push(id.to_string());
            }
        }
        match v["nextPageToken"].as_str() {
            Some(p) if !p.is_empty() && p != page => page = p.to_string(),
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
                    id: id.to_string(),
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

    // Keep the upload order (newest first).
    let order: HashMap<String, usize> = ids
        .iter()
        .enumerate()
        .map(|(i, id)| (id.clone(), i))
        .collect();
    videos.sort_by_key(|(id, _)| order.get(id).copied().unwrap_or(usize::MAX));
    let mut snap = Snapshot::new(Platform::YouTube, account);
    snap.videos = videos.into_iter().map(|(_, v)| v).collect();
    analytics(h, token, o, &mut snap);
    Ok(snap)
}

/// One Analytics report as rows of column name → value.
type Rows = Vec<HashMap<String, Value>>;

fn report(h: &Http, token: &str, q: &[(&str, &str)]) -> Result<Rows> {
    let mut query = vec![("ids", "channel==MINE")];
    query.extend_from_slice(q);
    let v = h.get(ANALYTICS, &query, Some(token))?;
    let cols: Vec<String> = v["columnHeaders"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|c| c["name"].as_str().map(String::from))
        .collect();
    let mut out = Vec::new();
    for r in v["rows"].as_array().into_iter().flatten() {
        let Some(cells) = r.as_array() else { continue };
        out.push(
            cols.iter()
                .cloned()
                .zip(cells.iter().cloned())
                .collect::<HashMap<_, _>>(),
        );
    }
    Ok(out)
}

fn days_ago(n: i64) -> String {
    (chrono::Local::now() - chrono::Duration::days(n))
        .format("%Y-%m-%d")
        .to_string()
}

const VIDEO_METRICS: &str = "views,estimatedMinutesWatched,averageViewDuration,averageViewPercentage,shares,dislikes,subscribersGained,subscribersLost,videosAddedToPlaylists";

/// Lifetime analytics per video (top videos report, 200 a page), merged into `videos`.
fn per_video(
    h: &Http,
    token: &str,
    videos: &mut [Video],
    o: &Options,
    notes: &mut Vec<String>,
) -> Result<()> {
    let today = super::today();
    let with_revenue = format!("{VIDEO_METRICS},estimatedRevenue");
    let index: HashMap<String, usize> = videos
        .iter()
        .enumerate()
        .map(|(i, v)| (v.id.clone(), i))
        .collect();
    let mut seen_kind = vec![false; videos.len()];
    // Ask for our videos by id (newest first, as listed), so a channel with
    // more videos than `max` still gets numbers for its newest ones.
    let ids: Vec<String> = videos.iter().map(|v| v.id.clone()).collect();
    let both = "video,creatorContentType";
    let attempts: Vec<(&str, &str)> = if o.revenue {
        vec![
            (both, with_revenue.as_str()),
            (both, VIDEO_METRICS),
            ("video", with_revenue.as_str()),
            ("video", VIDEO_METRICS),
        ]
    } else {
        vec![(both, VIDEO_METRICS), ("video", VIDEO_METRICS)]
    };
    let mut attempt = 0;
    let (mut dims, mut metrics) = attempts[0];
    let mut last_err: Option<anyhow::Error> = None;
    let mut chunks = ids.chunks(100);
    let mut chunk = chunks.next();
    while let Some(c) = chunk {
        let filter = format!("video=={}", c.join(","));
        let q = vec![
            ("startDate", "2005-04-23"),
            ("endDate", today.as_str()),
            ("metrics", metrics),
            ("dimensions", dims),
            ("filters", filter.as_str()),
            ("sort", "-views"),
            ("maxResults", "200"),
        ];
        let rows = match report(h, token, &q) {
            Ok(r) => r,
            // A channel without revenue access refuses the revenue metric, and
            // not every channel's report takes the content-type split: step
            // through the combinations, keeping as much as works.
            Err(e) if attempt + 1 < attempts.len() => {
                last_err = Some(e);
                attempt += 1;
                (dims, metrics) = attempts[attempt];
                continue;
            }
            Err(e) => return Err(e),
        };
        for r in rows {
            let Some(&i) = r
                .get("video")
                .and_then(|v| v.as_str())
                .and_then(|id| index.get(id))
            else {
                continue;
            };
            let v = &mut videos[i];
            let g = |k: &str| r.get(k).unwrap_or(&Value::Null);
            // A video can appear once per content type: add counts, keep averages.
            let add = |a: Option<u64>, b: Option<u64>| match (a, b) {
                (Some(x), Some(y)) => Some(x + y),
                (x, y) => x.or(y),
            };
            v.shares = add(v.shares, num(g("shares")));
            v.dislikes = add(v.dislikes, num(g("dislikes")));
            v.new_followers = add(v.new_followers, num(g("subscribersGained")));
            v.lost_followers = add(v.lost_followers, num(g("subscribersLost")));
            v.playlist_adds = add(v.playlist_adds, num(g("videosAddedToPlaylists")));
            v.minutes = match (v.minutes, float(g("estimatedMinutesWatched"))) {
                (Some(a), Some(b)) => Some(a + b),
                (a, b) => a.or(b),
            };
            v.avg_watch_s = float(g("averageViewDuration")).or(v.avg_watch_s);
            v.view_pct = float(g("averageViewPercentage")).or(v.view_pct);
            if let Some(r) = float(g("estimatedRevenue")) {
                v.revenue = Some(v.revenue.unwrap_or(0.0) + r);
            }
            if let Some(k) = g("creatorContentType").as_str().and_then(kind_name) {
                if !seen_kind[i] || k != "Video" {
                    v.kind = k.into();
                }
                seen_kind[i] = true;
            }
        }
        chunk = chunks.next();
    }
    if o.revenue
        && metrics == VIDEO_METRICS
        && let Some(e) = last_err
    {
        notes.push(format!(
            "revenue skipped (is the channel monetized?): {e:#}"
        ));
    }
    Ok(())
}

fn kind_name(k: &str) -> Option<&'static str> {
    match k {
        "SHORTS" | "shorts" => Some("Short"),
        "VIDEO_ON_DEMAND" | "videoOnDemand" => Some("Video"),
        "LIVE_STREAM" | "liveStream" => Some("Canlı"),
        _ => None,
    }
}

/// Channel totals and one row per day for the last 28 days.
fn recent(h: &Http, token: &str, o: &Options, snap: &mut Snapshot) -> Result<()> {
    let (from, to) = (days_ago(28), days_ago(1));
    let base =
        "views,estimatedMinutesWatched,subscribersGained,subscribersLost,likes,comments,shares";
    let rev = format!("{base},estimatedRevenue");
    let mut metrics = if o.revenue { rev.as_str() } else { base };
    let total = loop {
        match report(
            h,
            token,
            &[("startDate", &from), ("endDate", &to), ("metrics", metrics)],
        ) {
            Ok(r) => break r,
            Err(e) if metrics != base => {
                if !snap.notes.iter().any(|n| n.starts_with("revenue skipped")) {
                    snap.notes.push(format!(
                        "revenue skipped (is the channel monetized?): {e:#}"
                    ));
                }
                metrics = base;
            }
            Err(e) => return Err(e),
        }
    };
    if let Some(r) = total.first() {
        let g = |k: &str| r.get(k).unwrap_or(&Value::Null);
        let a = &mut snap.account.recent;
        a.views = num(g("views"));
        a.minutes = float(g("estimatedMinutesWatched"));
        a.new_followers = num(g("subscribersGained"));
        a.lost_followers = num(g("subscribersLost"));
        a.revenue = float(g("estimatedRevenue"));
    }
    for r in report(
        h,
        token,
        &[
            ("startDate", &from),
            ("endDate", &to),
            ("metrics", metrics),
            ("dimensions", "day"),
            ("sort", "day"),
        ],
    )? {
        let g = |k: &str| r.get(k).unwrap_or(&Value::Null);
        snap.days.push(Day {
            date: g("day").as_str().unwrap_or("").to_string(),
            views: num(g("views")),
            minutes: float(g("estimatedMinutesWatched")),
            new_followers: num(g("subscribersGained")),
            lost_followers: num(g("subscribersLost")),
            likes: num(g("likes")),
            comments: num(g("comments")),
            shares: num(g("shares")),
            revenue: float(g("estimatedRevenue")),
            ..Default::default()
        });
    }
    Ok(())
}

fn label(map: &[(&str, &str)], raw: &str) -> String {
    map.iter()
        .find(|(k, _)| *k == raw)
        .map(|(_, v)| v.to_string())
        .unwrap_or_else(|| {
            let t = raw.replace('_', " ").to_lowercase();
            let mut c = t.chars();
            c.next()
                .map(|f| f.to_uppercase().chain(c).collect())
                .unwrap_or_default()
        })
}

const OS: &[(&str, &str)] = &[
    ("ANDROID", "Android"),
    ("IOS", "iOS"),
    ("WINDOWS", "Windows"),
    ("MACINTOSH", "macOS"),
    ("LINUX", "Linux"),
];

const SHARING: &[(&str, &str)] = &[
    ("WHATS_APP", "WhatsApp"),
    ("COPY_PASTE", "Bağlantı kopyalama"),
    ("TWITTER", "X (Twitter)"),
    ("FACEBOOK", "Facebook"),
    ("FACEBOOK_MESSENGER", "Messenger"),
    ("REDDIT", "Reddit"),
    ("TELEGRAM", "Telegram"),
    ("EMAIL", "E-posta"),
];

const TRAFFIC: &[(&str, &str)] = &[
    ("SHORTS", "Shorts akışı"),
    ("YT_SEARCH", "YouTube araması"),
    ("RELATED_VIDEO", "Önerilen videolar"),
    ("SUBSCRIBER", "Göz atma (ana sayfa, abonelikler)"),
    ("YT_CHANNEL", "Kanal sayfası"),
    ("YT_OTHER_PAGE", "Diğer YouTube sayfaları"),
    ("YT_PLAYLIST_PAGE", "Oynatma listesi sayfası"),
    ("PLAYLIST", "Oynatma listeleri"),
    ("EXT_URL", "Dış siteler"),
    ("NO_LINK_OTHER", "Doğrudan veya bilinmiyor"),
    ("NO_LINK_EMBEDDED", "Yerleştirilmiş, bağlantısız"),
    ("NOTIFICATION", "Bildirimler"),
    ("END_SCREEN", "Bitiş ekranı"),
    ("ANNOTATION", "Kartlar ve notlar"),
    ("CAMPAIGN_CARD", "Kampanya kartı"),
    ("HASHTAGS", "Hashtag sayfaları"),
    ("SOUND_PAGE", "Ses sayfası"),
    ("VIDEO_REMIXES", "Remiksler"),
    ("ADVERTISING", "Reklam"),
    ("PROMOTED", "Tanıtım"),
    ("PRODUCT_PAGE", "Ürün sayfası"),
    ("LIVE_REDIRECT", "Canlı yayın yönlendirmesi"),
    ("SHORTS_CONTENT_LINKS", "Shorts bağlantıları"),
    ("IMMERSIVE_LIVE", "Canlı akış"),
];

const PLAYBACK: &[(&str, &str)] = &[
    ("WATCH", "İzleme sayfası"),
    ("SHORTS", "Shorts oynatıcı"),
    ("BROWSE", "Ana sayfa ve göz atma"),
    ("CHANNEL", "Kanal sayfası"),
    ("SEARCH", "Arama sonuçları"),
    ("EMBEDDED", "Başka siteye yerleştirilmiş"),
    ("EXTERNAL_APP", "Başka uygulama"),
    ("MOBILE", "Mobil"),
    ("YT_OTHER", "Diğer YouTube"),
];

const DEVICE: &[(&str, &str)] = &[
    ("MOBILE", "Telefon"),
    ("DESKTOP", "Bilgisayar"),
    ("TABLET", "Tablet"),
    ("TV", "TV"),
    ("GAME_CONSOLE", "Oyun konsolu"),
    ("UNKNOWN_PLATFORM", "Bilinmiyor"),
];

const SUBSCRIBED: &[(&str, &str)] = &[("SUBSCRIBED", "Abone"), ("UNSUBSCRIBED", "Abone değil")];

const GENDER: &[(&str, &str)] = &[
    ("female", "Kadın"),
    ("male", "Erkek"),
    ("user_specified", "Belirtilmemiş"),
];

/// "age18-24" → "18-24", "age65-" → "65+".
fn age(s: &str) -> String {
    let a = s.trim_start_matches("age");
    match a.strip_suffix('-') {
        Some(x) => format!("{x}+"),
        None => a.to_string(),
    }
}

/// One breakdown report: the dimension, extra query, where it goes and how
/// raw values are named (`None` keeps them as they are, like country codes).
#[derive(Clone, Copy)]
struct Part {
    dim: &'static str,
    extra: &'static [(&'static str, &'static str)],
    table: Table,
    kind: &'static str,
    names: Option<&'static [(&'static str, &'static str)]>,
}

const PARTS: [Part; 7] = [
    Part {
        dim: "insightTrafficSourceType",
        extra: &[],
        table: Table::Traffic,
        kind: "Trafik kaynağı",
        names: Some(TRAFFIC),
    },
    Part {
        dim: "insightPlaybackLocationType",
        extra: &[],
        table: Table::Traffic,
        kind: "Oynatma yeri",
        names: Some(PLAYBACK),
    },
    Part {
        dim: "sharingService",
        extra: &[("metrics", "shares"), ("sort", "-shares")],
        table: Table::Traffic,
        kind: "Paylaşıldığı yer",
        names: Some(SHARING),
    },
    Part {
        dim: "country",
        extra: &[("sort", "-views"), ("maxResults", "25")],
        table: Table::Audience,
        kind: "Ülke",
        names: None,
    },
    Part {
        dim: "deviceType",
        extra: &[],
        table: Table::Audience,
        kind: "Cihaz",
        names: Some(DEVICE),
    },
    Part {
        dim: "operatingSystem",
        extra: &[],
        table: Table::Audience,
        kind: "İşletim sistemi",
        names: Some(OS),
    },
    Part {
        dim: "subscribedStatus",
        extra: &[],
        table: Table::Audience,
        kind: "Abonelik",
        names: Some(SUBSCRIBED),
    },
];

/// Views / watch time split by one dimension over the last 28 days, with each
/// value's share.
fn split(h: &Http, token: &str, part: &Part, snap: &mut Snapshot) -> Result<()> {
    let Part {
        dim,
        extra,
        table,
        kind,
        names,
    } = *part;
    let (from, to) = (days_ago(28), days_ago(1));
    let mut q = vec![
        ("startDate", from.as_str()),
        ("endDate", to.as_str()),
        ("dimensions", dim),
    ];
    q.extend_from_slice(extra);
    if !q.iter().any(|(k, _)| *k == "metrics") {
        q.push(("metrics", "views,estimatedMinutesWatched"));
    }
    let rows = report(h, token, &q)?;
    let metric = if dim == "sharingService" {
        "shares"
    } else {
        "views"
    };
    let total: u64 = rows
        .iter()
        .filter_map(|r| r.get(metric).and_then(num))
        .sum();
    for r in rows {
        let raw = r.get(dim).and_then(|v| v.as_str()).unwrap_or("");
        let n = r.get(metric).and_then(num);
        snap.breakdowns.push((
            table,
            Slice {
                kind: kind.into(),
                value: names.map_or_else(|| raw.to_string(), |m| label(m, raw)),
                share: n
                    .filter(|_| total > 0)
                    .map(|n| n as f64 * 100.0 / total as f64),
                views: if metric == "views" { n } else { None },
                minutes: r.get("estimatedMinutesWatched").and_then(float),
                count: if metric == "shares" { n } else { None },
            },
        ));
    }
    Ok(())
}

/// Age and gender of logged-in viewers over the last 28 days.
fn demographics(h: &Http, token: &str, snap: &mut Snapshot) -> Result<()> {
    let (from, to) = (days_ago(28), days_ago(1));
    let rows = report(
        h,
        token,
        &[
            ("startDate", &from),
            ("endDate", &to),
            ("dimensions", "ageGroup,gender"),
            ("metrics", "viewerPercentage"),
            ("sort", "ageGroup,gender"),
        ],
    )?;
    let mut ages: Vec<(String, f64)> = Vec::new();
    let mut genders: Vec<(String, f64)> = Vec::new();
    for r in &rows {
        let p = r.get("viewerPercentage").and_then(float).unwrap_or(0.0);
        let a = age(r.get("ageGroup").and_then(|v| v.as_str()).unwrap_or(""));
        let g = label(
            GENDER,
            r.get("gender").and_then(|v| v.as_str()).unwrap_or(""),
        );
        for (list, key) in [(&mut ages, a), (&mut genders, g)] {
            match list.iter_mut().find(|(k, _)| *k == key) {
                Some(e) => e.1 += p,
                None => list.push((key, p)),
            }
        }
    }
    for (kind, list) in [("Yaş", ages), ("Cinsiyet", genders)] {
        for (value, share) in list {
            snap.breakdowns.push((
                Table::Audience,
                Slice {
                    kind: kind.into(),
                    value,
                    share: Some(share),
                    ..Default::default()
                },
            ));
        }
    }
    Ok(())
}

/// The retention curve of one video, sampled at 0 %, 10 % … 100 %.
fn retention(h: &Http, token: &str, v: &Video) -> Result<Retention> {
    let filter = format!("video=={}", v.id);
    let rows = report(
        h,
        token,
        &[
            ("startDate", "2005-04-23"),
            ("endDate", &super::today()),
            ("dimensions", "elapsedVideoTimeRatio"),
            ("metrics", "audienceWatchRatio,relativeRetentionPerformance"),
            ("filters", &filter),
            ("sort", "elapsedVideoTimeRatio"),
        ],
    )?;
    let curve: Vec<(f64, Option<f64>, Option<f64>)> = rows
        .iter()
        .filter_map(|r| {
            Some((
                r.get("elapsedVideoTimeRatio").and_then(float)?,
                r.get("audienceWatchRatio").and_then(float),
                r.get("relativeRetentionPerformance").and_then(float),
            ))
        })
        .collect();
    let points = (0..=10)
        .map(|i| {
            let at = i as f64 / 10.0;
            curve
                .iter()
                .min_by(|a, b| (a.0 - at).abs().total_cmp(&(b.0 - at).abs()))
                .filter(|c| (c.0 - at).abs() <= 0.05)
                .and_then(|c| c.1)
                .map(|x| x * 100.0)
        })
        .collect();
    let rel: Vec<f64> = curve.iter().filter_map(|c| c.2).collect();
    Ok(Retention {
        title: v.title.clone(),
        url: v.url.clone(),
        date: v.date.clone(),
        points,
        relative: (!rel.is_empty()).then(|| rel.iter().sum::<f64>() / rel.len() as f64),
    })
}

/// Everything the Analytics API adds; each part is optional and a failure only
/// leaves a note (a token without the analytics scope still gets the counts).
fn analytics(h: &Http, token: &str, o: &Options, snap: &mut Snapshot) {
    let mut notes = Vec::new();
    if let Err(e) = per_video(h, token, &mut snap.videos, o, &mut notes) {
        let denied = super::denied(&e);
        notes.push(format!("video analytics skipped: {e:#}"));
        snap.notes.append(&mut notes);
        // Without the analytics scope nothing below works either.
        if denied {
            return;
        }
    } else {
        snap.notes.append(&mut notes);
    }
    if let Err(e) = recent(h, token, o, snap) {
        snap.notes.push(format!("daily analytics skipped: {e:#}"));
    }
    for part in &PARTS {
        if let Err(e) = split(h, token, part, snap) {
            snap.notes.push(format!("{} skipped: {e:#}", part.kind));
        }
    }
    if let Err(e) = demographics(h, token, snap) {
        snap.notes.push(format!("age and gender skipped: {e:#}"));
    }
    // Newest videos first (the upload playlist order).
    let mut failed = 0;
    for v in snap.videos.iter().take(o.retention) {
        match retention(h, token, v) {
            Ok(r) if r.points.iter().any(|p| p.is_some()) => snap.retention.push(r),
            Ok(_) => {}
            Err(_) => failed += 1,
        }
    }
    if failed > 0 {
        snap.notes
            .push(format!("retention unavailable for {failed} videos"));
    }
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
    fn names_ages_and_sources() {
        assert_eq!(age("age18-24"), "18-24");
        assert_eq!(age("age65-"), "65+");
        assert_eq!(label(TRAFFIC, "SHORTS"), "Shorts akışı");
        assert_eq!(label(SHARING, "WHATS_APP"), "WhatsApp");
        assert_eq!(label(&[], "NO_LINK_OTHER"), "No link other");
        assert_eq!(kind_name("SHORTS"), Some("Short"));
    }

    #[test]
    fn consent_url_asks_offline_access() {
        let c = Creds {
            id: "id.apps".into(),
            secret: "s".into(),
        };
        let u = authorize_url(&c, "https://n.example/callback/youtube", "st", "v", false);
        assert!(u.starts_with(AUTH));
        assert!(!u.contains("monetary"));
        assert!(
            authorize_url(&c, "https://n.example/callback/youtube", "st", "v", true)
                .contains("yt-analytics-monetary.readonly")
        );
        assert!(u.contains("access_type=offline"));
        assert!(u.contains("redirect_uri=https%3A%2F%2Fn.example%2Fcallback%2Fyoutube"));
        assert!(u.contains("yt-analytics.readonly"));
    }
}
