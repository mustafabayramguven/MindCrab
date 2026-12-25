//! Errors handed to Kotlin. Messages are short and safe to show in the UI.

#[derive(Debug, thiserror::Error, uniffi::Error)]
pub enum CoreError {
    #[error("server address and token are not set")]
    NotConfigured,
    #[error("the server address must start with https://")]
    Insecure,
    #[error("wrong token")]
    Unauthorized,
    #[error("no connection: {msg}")]
    Network { msg: String },
    #[error("server error {status}: {msg}")]
    Server { status: u16, msg: String },
    #[error("not found: {msg}")]
    NotFound { msg: String },
    #[error("changed meanwhile: {msg}")]
    Conflict { msg: String },
    #[error("storage error: {msg}")]
    Storage { msg: String },
}

impl From<std::io::Error> for CoreError {
    fn from(e: std::io::Error) -> Self {
        CoreError::Storage { msg: e.to_string() }
    }
}

impl From<serde_json::Error> for CoreError {
    fn from(e: serde_json::Error) -> Self {
        CoreError::Storage { msg: e.to_string() }
    }
}

impl CoreError {
    pub fn is_network(&self) -> bool {
        matches!(self, CoreError::Network { .. })
    }
}
