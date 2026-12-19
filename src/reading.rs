//! Optional read-only ReadCrab integration. Only aggregate fields cross into the UI.
use super::*;

fn connection() -> Option<(String, String)> {
    let url = std::env::var("READCRAB_URL").ok()?;
    let token = std::env::var("READCRAB_STATS_TOKEN").ok()?;
    let uri = url.parse::<Uri>().ok()?;
    if !matches!(uri.scheme_str(), Some("https" | "http"))
        || uri.host().is_none()
        || uri.query().is_some()
        || token.trim().len() < 32
    {
        return None;
    }
    Some((url, token))
}

pub(super) fn enabled() -> bool {
    connection().is_some()
}

#[derive(Deserialize, serde::Serialize)]
pub(super) struct Summary {
    daily: Vec<Day>,
    goal: Goal,
    streak_current: u64,
    streak_min_seconds: u64,
}

#[derive(Deserialize, serde::Serialize)]
struct Day {
    date: String,
    seconds: u64,
    pages: u64,
}

#[derive(Deserialize, serde::Serialize)]
struct Goal {
    year: u32,
    done: u64,
    target: Option<u64>,
}

#[derive(Deserialize)]
pub(super) struct Period {
    today: String,
}

pub(super) async fn reading(Query(period): Query<Period>) -> ApiResult<Json<Summary>> {
    let (url, token) =
        connection().ok_or(ApiError(StatusCode::NOT_FOUND, "Reading disabled".into()))?;
    let today = period
        .today
        .parse::<chrono::NaiveDate>()
        .map_err(|_| ApiError(StatusCode::BAD_REQUEST, "Invalid date".into()))?;
    let result = tokio::task::spawn_blocking(move || -> anyhow::Result<Summary> {
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(5)))
            .max_redirects(0)
            .build()
            .into();
        let mut response = agent
            .get(format!(
                "{}/api/integrations/reading?today={today}",
                url.trim_end_matches('/')
            ))
            .header("Authorization", format!("Bearer {token}"))
            .call()?;
        anyhow::ensure!(response.status().is_success());
        let data: Summary = response.body_mut().with_config().limit(65536).read_json()?;
        anyhow::ensure!(data.daily.len() == 30);
        for (offset, day) in data.daily.iter().rev().enumerate() {
            anyhow::ensure!(
                today.checked_sub_days(chrono::Days::new(offset as u64)) == Some(day.date.parse()?)
            );
        }
        Ok(data)
    })
    .await;
    match result {
        Ok(Ok(data)) => Ok(Json(data)),
        _ => Err(ApiError(
            StatusCode::BAD_GATEWAY,
            "ReadCrab unavailable".into(),
        )),
    }
}
