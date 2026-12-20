use serde::Serialize;

/// Optional URLs of sibling sub-applications shown in each app's navigation switcher.
#[derive(Debug, Clone, Default, Serialize)]
pub struct AppLinks {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mindcrab: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub intcrab: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub daycrab: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub canvascrab: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub docscrab: Option<String>,
}

impl AppLinks {
    pub fn from_env() -> Self {
        let get = |k: &str| {
            std::env::var(k)
                .ok()
                .map(|s| s.trim().trim_end_matches('/').to_string())
                .filter(|s| !s.is_empty())
        };
        Self {
            mindcrab: get("CRAB_MINDCRAB_URL"),
            intcrab: get("CRAB_INTCRAB_URL"),
            daycrab: get("CRAB_DAYCRAB_URL"),
            canvascrab: get("CRAB_CANVASCRAB_URL"),
            docscrab: get("CRAB_DOCSCRAB_URL"),
        }
    }
}
