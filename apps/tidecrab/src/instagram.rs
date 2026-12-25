//! Instagram profile counts, media list and insights. Needs a Business or
//! Creator account. Two ways in, with the same metrics:
//! - Instagram Login: an `IGAA...` token, read from graph.instagram.com and
//!   refreshed every 60 days;
//! - Facebook Login (Meta's "Unified login", the only one newer apps get): an
//!   `EAA...` user, page or system-user token, read from graph.facebook.com
//!   through the Instagram account linked to a Facebook page.

use super::http::{Http, float, is_id, num, with_query};
use super::{Account, Creds, Day, Options, Platform, Slice, Snapshot, Story, Table, Token, Video};
use anyhow::{Result, anyhow, bail};
use serde_json::Value;

const AUTH: &str = "https://www.instagram.com/oauth/authorize";
const CODE: &str = "https://api.instagram.com/oauth/access_token";
const GRAPH: &str = "https://graph.instagram.com";
const FACEBOOK: &str = "https://graph.facebook.com";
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

/// Insight metrics that exist for each kind of media: the full set, then a safe
/// fallback (some metrics are still "in development" and may be refused).
fn metrics(product: &str, media_type: &str) -> Option<(&'static str, &'static str)> {
    match (product, media_type) {
        (_, _) if product == "STORY" => None,
        ("REELS", _) => Some((
            "views,reach,saved,shares,total_interactions,ig_reels_avg_watch_time,ig_reels_video_view_total_time,reels_skip_rate",
            "views,reach,saved,shares,ig_reels_avg_watch_time",
        )),
        (_, "VIDEO" | "IMAGE" | "CAROUSEL_ALBUM") => Some((
            "views,reach,saved,shares,total_interactions,profile_visits,follows",
            "views,reach,saved,shares",
        )),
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

/// A token made through Facebook Login (`EAA...`), read from graph.facebook.com.
pub fn is_facebook(token: &str) -> bool {
    token.starts_with("EAA")
}

/// Permissions a Facebook Login token needs, and what TideCrab can't read without each.
const FACEBOOK_PERMISSIONS: [(&str, &str); 3] = [
    ("instagram_basic", "the profile and posts"),
    (
        "instagram_manage_insights",
        "any insight (views, reach, daily numbers, audience, story numbers)",
    ),
    (
        "pages_show_list",
        "which Instagram account is linked to its Facebook page (set TIDECRAB_IG_USER_ID)",
    ),
];

/// Granted permissions of a Facebook Login token, or None when it can't be told.
fn permissions(h: &Http, token: &str) -> Option<Vec<String>> {
    let v = h
        .get(
            &format!("{FACEBOOK}/{VERSION}/me/permissions"),
            &[("access_token", token)],
            None,
        )
        .ok()?;
    let granted = v["data"]
        .as_array()?
        .iter()
        .filter(|p| p["status"] == "granted")
        .filter_map(|p| p["permission"].as_str().map(String::from))
        .collect();
    Some(granted)
}

fn lacks(granted: &Option<Vec<String>>, name: &str) -> bool {
    granted
        .as_ref()
        .is_some_and(|g| !g.iter().any(|p| p == name))
}

fn permission_note(name: &str) -> String {
    let lost = FACEBOOK_PERMISSIONS
        .iter()
        .find(|(n, _)| *n == name)
        .map_or("", |(_, l)| l);
    format!("the token lacks the {name} permission, so TideCrab can't read {lost}")
}

/// The Instagram account a Facebook Login token reads: the configured id, the
/// page's own account (page tokens), or that of the token's pages.
fn facebook_user(
    h: &Http,
    token: &str,
    configured: Option<u64>,
    notes: &mut Vec<String>,
) -> Result<String> {
    if let Some(id) = configured {
        return Ok(id.to_string());
    }
    let field = "instagram_business_account{id,username}";
    if let Ok(v) = h.get(
        &format!("{FACEBOOK}/{VERSION}/me"),
        &[("fields", field), ("access_token", token)],
        None,
    ) && let Some(id) = v["instagram_business_account"]["id"]
        .as_str()
        .filter(|i| is_id(i))
    {
        return Ok(id.to_string());
    }
    let v = h.get(
        &format!("{FACEBOOK}/{VERSION}/me/accounts"),
        &[("fields", field), ("limit", "100"), ("access_token", token)],
        None,
    )?;
    let found: Vec<(String, String)> = v["data"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|p| {
            let a = &p["instagram_business_account"];
            Some((
                a["id"].as_str().filter(|i| is_id(i))?.to_string(),
                a["username"].as_str().unwrap_or("").to_string(),
            ))
        })
        .collect();
    match found.as_slice() {
        [] => bail!(
            "no Instagram professional account is linked to this token's Facebook pages; \
             link it to a page, or set TIDECRAB_IG_USER_ID"
        ),
        [(id, _)] => Ok(id.clone()),
        [(id, name), ..] => {
            notes.push(format!(
                "{} Instagram accounts reachable; reading @{name} (set TIDECRAB_IG_USER_ID to pick another)",
                found.len()
            ));
            Ok(id.clone())
        }
    }
}

pub fn fetch(h: &Http, token: &str, o: &Options) -> Result<Snapshot> {
    let max = o.max;
    let mut notes = Vec::new();
    // Without the insights permission every insight call fails: skip them all
    // and say why once, instead of a note per kind of number.
    let mut insights = true;
    let (base, node, fields) = if is_facebook(token) {
        let granted = permissions(h, token);
        let mut wanted = vec!["instagram_basic", "instagram_manage_insights"];
        if o.ig_user.is_none() {
            wanted.push("pages_show_list");
        }
        for name in wanted {
            if lacks(&granted, name) {
                notes.push(permission_note(name));
            }
        }
        insights = !lacks(&granted, "instagram_manage_insights");
        let id = facebook_user(h, token, o.ig_user, &mut notes)?;
        (
            FACEBOOK,
            id,
            "id,username,followers_count,follows_count,media_count",
        )
    } else {
        (
            GRAPH,
            "me".to_string(),
            "user_id,username,followers_count,follows_count,media_count",
        )
    };
    let me = h.get(
        &format!("{base}/{VERSION}/{node}"),
        &[("fields", fields), ("access_token", token)],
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
    let (mut pages, mut last) = (1, String::new());
    let mut v = h.get(
        &format!("{base}/{VERSION}/{node}/media"),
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
        // Take the page instead of copying it, and keep only the short title
        // of each caption (captions run to 2,200 characters).
        if let Some(Value::Array(a)) = v.get_mut("data").map(Value::take) {
            for mut m in a {
                if let Some(c) = m["caption"].as_str() {
                    let t = super::clean_title(c);
                    m["caption"] = Value::String(t);
                }
                media.push(m);
            }
        }
        if media.len() >= max {
            break;
        }
        let Some(after) = v["paging"]["cursors"]["after"].as_str().map(String::from) else {
            break;
        };
        // 50 a page: 20 pages cover the 1000-item maximum; more means a loop.
        if v["paging"]["next"].as_str().is_none() || after == last || pages >= 40 {
            break;
        }
        pages += 1;
        v = h.get(
            &format!("{base}/{VERSION}/{node}/media"),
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
        last = after;
    }
    media.truncate(max);
    // Ids go into request paths.
    media.retain(|m| m["id"].as_str().is_some_and(is_id));

    let mut videos = Vec::with_capacity(media.len());
    let mut failed = 0;
    // Post kinds whose full metric set was refused once: ask the safe set
    // straight away for the rest of the run (half the calls).
    let mut safe_only: Vec<(String, String)> = Vec::new();
    let (mut views_sum, mut likes_sum, mut any_views) = (0u64, 0u64, false);
    for m in &media {
        let id = m["id"].as_str().unwrap_or("");
        let product = m["media_product_type"].as_str().unwrap_or("FEED");
        let mtype = m["media_type"].as_str().unwrap_or("");
        let mut vid = Video {
            id: id.to_string(),
            // Already shortened while paging.
            title: m["caption"]
                .as_str()
                .map(String::from)
                .unwrap_or_else(|| super::clean_title("")),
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
        if insights && let Some((full, safe)) = metrics(product, mtype) {
            let get = |ms: &str| {
                h.get(
                    &format!("{base}/{VERSION}/{id}/insights"),
                    &[("metric", ms), ("access_token", token)],
                    None,
                )
            };
            let pair = (product.to_string(), mtype.to_string());
            let res = if safe_only.contains(&pair) {
                get(safe)
            } else {
                get(full).or_else(|_| {
                    let r = get(safe);
                    if r.is_ok() {
                        safe_only.push(pair);
                    }
                    r
                })
            };
            match res {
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
    let user_id = if base == FACEBOOK {
        node.clone()
    } else {
        me["user_id"]
            .as_str()
            .filter(|i| is_id(i))
            .map(String::from)
            .or_else(|| me["user_id"].as_u64().map(|n| n.to_string()))
            .unwrap_or_else(|| "me".into())
    };
    let mut snap = Snapshot::new(Platform::Instagram, account);
    snap.videos = videos;
    snap.notes = notes;
    let ctx = Ctx {
        h,
        base,
        token,
        user: &user_id,
        insights,
    };
    if insights {
        if let Err(e) = ctx.recent(&mut snap) {
            snap.notes.push(format!("account insights skipped: {e:#}"));
        }
        if let Err(e) = ctx.days(&mut snap) {
            snap.notes.push(format!("daily insights skipped: {e:#}"));
        }
        ctx.demographics(&mut snap);
    }
    if let Err(e) = ctx.stories(&username, &mut snap) {
        snap.notes.push(format!("stories skipped: {e:#}"));
    }
    Ok(snap)
}

struct Ctx<'a> {
    h: &'a Http,
    /// graph.instagram.com or graph.facebook.com.
    base: &'a str,
    token: &'a str,
    user: &'a str,
    /// The token may read insights.
    insights: bool,
}

/// The single value of an insight entry (`values[0].value` or `total_value.value`).
fn value(m: &Value) -> &Value {
    if m["values"].is_array() {
        &m["values"][0]["value"]
    } else {
        &m["total_value"]["value"]
    }
}

/// `(dimension value, count)` pairs of the first breakdown of an insight entry.
fn breakdown(m: &Value) -> Vec<(String, u64)> {
    m["total_value"]["breakdowns"][0]["results"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|r| {
            let dims = r["dimension_values"].as_array()?;
            // Demographics put the timeframe first; the value we want is last.
            let key = dims.last()?.as_str()?.to_string();
            Some((key, num(&r["value"])?))
        })
        .collect()
}

const ACCOUNT_METRICS: &str =
    "reach,profile_views,accounts_engaged,total_interactions,website_clicks,views";

impl Ctx<'_> {
    fn insights(&self, q: &[(&str, &str)]) -> Result<Value> {
        let mut query = q.to_vec();
        query.push(("access_token", self.token));
        self.h.get(
            &format!("{}/{VERSION}/{}/insights", self.base, self.user),
            &query,
            None,
        )
    }

    fn window() -> (String, String) {
        let now = chrono::Utc::now().timestamp();
        ((now - 28 * 86400).to_string(), now.to_string())
    }

    /// Account totals over the last 28 days.
    fn recent(&self, snap: &mut Snapshot) -> Result<()> {
        let (since, until) = Self::window();
        let period = |ms: &str| {
            self.insights(&[
                ("metric", ms),
                ("period", "day"),
                ("metric_type", "total_value"),
                ("since", &since),
                ("until", &until),
            ])
        };
        // All at once; if one metric is refused, ask one by one.
        let mut entries: Vec<Value> = match period(ACCOUNT_METRICS) {
            Ok(v) => v["data"].as_array().cloned().unwrap_or_default(),
            Err(_) => ACCOUNT_METRICS
                .split(',')
                .filter_map(|m| period(m).ok())
                .filter_map(|v| v["data"][0].as_object().map(|o| Value::Object(o.clone())))
                .collect(),
        };
        if entries.is_empty() {
            bail!("Instagram returned no account insights");
        }
        if let Ok(v) = self.insights(&[
            ("metric", "follows_and_unfollows"),
            ("period", "day"),
            ("metric_type", "total_value"),
            ("breakdown", "follow_type"),
            ("since", &since),
            ("until", &until),
        ]) {
            entries.extend(v["data"].as_array().cloned().unwrap_or_default());
        }
        let r = &mut snap.account.recent;
        for m in &entries {
            let v = value(m);
            match m["name"].as_str().unwrap_or("") {
                "reach" => r.reach = num(v),
                "profile_views" => r.profile_views = num(v),
                "accounts_engaged" => r.engaged = num(v),
                "total_interactions" => r.interactions = num(v),
                "website_clicks" => r.website_clicks = num(v),
                "views" => r.views = num(v),
                "follows_and_unfollows" => {
                    for (k, n) in breakdown(m) {
                        match k.to_ascii_uppercase().as_str() {
                            "FOLLOWER" => r.new_followers = Some(n),
                            "NON_FOLLOWER" => r.lost_followers = Some(n),
                            _ => {}
                        }
                    }
                }
                _ => {}
            }
        }
        Ok(())
    }

    /// Daily reach and new followers (time series) for the last 28 days.
    fn days(&self, snap: &mut Snapshot) -> Result<()> {
        let (since, until) = Self::window();
        let mut by_day: Vec<Day> = Vec::new();
        let mut errors = 0;
        for metric in ["reach", "follower_count"] {
            let v = match self.insights(&[
                ("metric", metric),
                ("period", "day"),
                ("metric_type", "time_series"),
                ("since", &since),
                ("until", &until),
            ]) {
                Ok(v) => v,
                Err(_) => {
                    errors += 1;
                    continue;
                }
            };
            for p in v["data"][0]["values"].as_array().into_iter().flatten() {
                // `end_time` is the end of the day measured: the day before.
                let Some(date) = p["end_time"]
                    .as_str()
                    .and_then(|t| t.get(..10))
                    .and_then(|d| chrono::NaiveDate::parse_from_str(d, "%Y-%m-%d").ok())
                    .and_then(|d| d.pred_opt())
                    .map(|d| d.format("%Y-%m-%d").to_string())
                else {
                    continue;
                };
                let i = match by_day.iter().position(|d| d.date == date) {
                    Some(i) => i,
                    None => {
                        by_day.push(Day {
                            date,
                            ..Default::default()
                        });
                        by_day.len() - 1
                    }
                };
                if metric == "reach" {
                    by_day[i].reach = num(&p["value"]);
                } else {
                    // `follower_count` is followers gained that day, not the total.
                    by_day[i].new_followers = num(&p["value"]);
                }
            }
        }
        if errors == 2 {
            bail!("Instagram returned no daily insights");
        }
        by_day.sort_by(|a, b| a.date.cmp(&b.date));
        snap.days = by_day;
        Ok(())
    }

    /// Follower and engaged-audience age, gender, country and city.
    fn demographics(&self, snap: &mut Snapshot) {
        let mut skipped = 0;
        for (metric, who) in [
            ("follower_demographics", "Takipçi"),
            ("engaged_audience_demographics", "Etkileşen kitle"),
        ] {
            for (dim, kind) in [
                ("age", "yaş"),
                ("gender", "cinsiyet"),
                ("country", "ülke"),
                ("city", "şehir"),
            ] {
                let v = match self.insights(&[
                    ("metric", metric),
                    ("period", "lifetime"),
                    ("timeframe", "this_month"),
                    ("breakdown", dim),
                    ("metric_type", "total_value"),
                ]) {
                    Ok(v) => v,
                    Err(_) => {
                        skipped += 1;
                        continue;
                    }
                };
                let parts = breakdown(&v["data"][0]);
                let total: u64 = parts.iter().map(|(_, n)| n).sum();
                for (k, n) in parts {
                    let value = match (dim, k.as_str()) {
                        ("gender", "F") => "Kadın".to_string(),
                        ("gender", "M") => "Erkek".to_string(),
                        ("gender", "U") => "Belirtilmemiş".to_string(),
                        _ => k,
                    };
                    snap.breakdowns.push((
                        Table::Audience,
                        Slice {
                            kind: format!("{who} {kind}"),
                            value,
                            share: (total > 0).then_some(n as f64 * 100.0 / total as f64),
                            count: Some(n),
                            ..Default::default()
                        },
                    ));
                }
            }
        }
        if skipped > 0 {
            snap.notes.push(format!(
                "{skipped} audience breakdowns unavailable (Instagram needs 100+ followers or engagements)"
            ));
        }
    }

    /// Stories live 24 hours, and so do their insights: each run saves what is
    /// up now, and rows of older stories stay in the note.
    fn stories(&self, username: &str, snap: &mut Snapshot) -> Result<()> {
        let v = self.h.get(
            &format!("{}/{VERSION}/{}/stories", self.base, self.user),
            &[
                ("fields", "id,media_type,permalink,timestamp"),
                ("access_token", self.token),
            ],
            None,
        )?;
        let mut few = 0;
        for m in v["data"].as_array().into_iter().flatten() {
            let id = m["id"].as_str().unwrap_or("");
            if !is_id(id) {
                continue;
            }
            let mut st = Story {
                url: m["permalink"]
                    .as_str()
                    .filter(|p| !p.is_empty())
                    .map(String::from)
                    .unwrap_or_else(|| {
                        format!("https://www.instagram.com/stories/{username}/{id}/")
                    }),
                date: m["timestamp"]
                    .as_str()
                    .unwrap_or("")
                    .chars()
                    .take(10)
                    .collect(),
                kind: if m["media_type"].as_str() == Some("VIDEO") {
                    "Video".into()
                } else {
                    "Fotoğraf".into()
                },
                ..Default::default()
            };
            if !self.insights {
                snap.stories.push(st);
                continue;
            }
            let get = |q: &[(&str, &str)]| {
                let mut query = q.to_vec();
                query.push(("access_token", self.token));
                self.h.get(
                    &format!("{}/{VERSION}/{id}/insights", self.base),
                    &query,
                    None,
                )
            };
            match get(&[(
                "metric",
                "views,reach,replies,shares,total_interactions,follows,profile_visits",
            )]) {
                Ok(ins) => {
                    for m in ins["data"].as_array().into_iter().flatten() {
                        let v = num(value(m));
                        match m["name"].as_str().unwrap_or("") {
                            "views" => st.views = v,
                            "reach" => st.reach = v,
                            "replies" => st.replies = v,
                            "shares" => st.shares = v,
                            "total_interactions" => st.interactions = v,
                            "follows" => st.follows = v,
                            "profile_visits" => st.profile_visits = v,
                            _ => {}
                        }
                    }
                }
                // Fewer than 5 viewers: Instagram keeps the numbers back.
                Err(_) => few += 1,
            }
            if let Ok(nav) = get(&[
                ("metric", "navigation"),
                ("breakdown", "story_navigation_action_type"),
            ]) {
                for (k, n) in breakdown(&nav["data"][0]) {
                    match k.to_ascii_uppercase().as_str() {
                        "TAP_FORWARD" => st.tap_forward = Some(n),
                        "TAP_BACK" => st.tap_back = Some(n),
                        "TAP_EXIT" => st.tap_exit = Some(n),
                        "SWIPE_FORWARD" => st.swipe_forward = Some(n),
                        _ => {}
                    }
                }
            }
            snap.stories.push(st);
        }
        if few > 0 {
            snap.notes
                .push(format!("{few} stories have too few viewers for insights"));
        }
        Ok(())
    }
}

fn apply_insights(v: &mut Video, ins: &Value) {
    for m in ins["data"].as_array().into_iter().flatten() {
        let val = value(m);
        match m["name"].as_str().unwrap_or("") {
            "views" => v.views = num(val),
            "reach" => v.reach = num(val),
            "saved" => v.saves = num(val),
            "shares" => v.shares = num(val),
            "total_interactions" => v.interactions = num(val),
            "profile_visits" => v.profile_visits = num(val),
            "follows" => v.new_followers = num(val),
            "reels_skip_rate" => v.skip_pct = float(val),
            // Milliseconds.
            "ig_reels_avg_watch_time" => {
                v.avg_watch_s = float(val).map(|ms| (ms / 100.0).round() / 10.0)
            }
            "ig_reels_video_view_total_time" => v.minutes = float(val).map(|ms| ms / 60_000.0),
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
    fn reads_breakdowns() {
        let m = json!({"total_value":{"breakdowns":[{"dimension_keys":["timeframe","country"],
            "results":[{"dimension_values":["THIS_MONTH","TR"],"value":7},
                       {"dimension_values":["THIS_MONTH","DE"],"value":3}]}]}});
        assert_eq!(
            breakdown(&m),
            vec![("TR".to_string(), 7), ("DE".to_string(), 3)]
        );
    }

    #[test]
    fn tells_token_kinds_and_permissions_apart() {
        assert!(is_facebook("EAAGm0PX4ZCpsBAO"));
        assert!(!is_facebook("IGAAexample"));
        let g = Some(vec!["instagram_basic".to_string()]);
        assert!(lacks(&g, "instagram_manage_insights"));
        assert!(!lacks(&g, "instagram_basic"));
        // Unknown permissions: assume granted and let the calls tell.
        assert!(!lacks(&None, "instagram_manage_insights"));
        assert!(permission_note("instagram_manage_insights").contains("can't read any insight"));
    }

    #[test]
    fn picks_metrics_per_media() {
        assert!(
            metrics("REELS", "VIDEO")
                .unwrap()
                .0
                .contains("reels_skip_rate")
        );
        assert_eq!(metrics("STORY", "IMAGE"), None);
        assert_eq!(
            metrics("FEED", "CAROUSEL_ALBUM").unwrap().1,
            "views,reach,saved,shares"
        );
        assert_eq!(kind("REELS", "VIDEO"), "Reel");
    }
}
