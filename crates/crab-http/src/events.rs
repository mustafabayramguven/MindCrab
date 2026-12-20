use crate::BaseState;
use axum::Json;
use axum::extract::State;
use axum::response::sse::{Event, KeepAlive, Sse};
use serde_json::{Value, json};
use std::sync::Arc;

pub async fn session_info(State(st): State<Arc<BaseState>>) -> Json<Value> {
    let s = &st.app.settings;
    Json(json!({
        "ok": true,
        "app": st.cfg.app_name,
        "version": env!("CARGO_PKG_VERSION"),
        "settings": {
            "daily_dir": s.daily_dir,
            "memory_dir": s.memory_dir,
            "templates_dir": s.templates_dir,
            "attachments_dir": s.attachments_dir,
        },
        "apps": st.cfg.links,
    }))
}

pub async fn sse_events(
    State(st): State<Arc<BaseState>>,
) -> Sse<impl futures_util::Stream<Item = Result<Event, std::convert::Infallible>>> {
    use futures_util::StreamExt;
    use tokio::sync::broadcast::error::RecvError;
    let rx = st.app.events.subscribe();
    let stream = futures_util::stream::unfold(rx, |mut rx| async move {
        match rx.recv().await {
            Ok(msg) => Some((Ok(Event::default().data(msg)), rx)),
            Err(RecvError::Lagged(_)) => {
                Some((Ok(Event::default().data(r#"{"type":"sync"}"#)), rx))
            }
            Err(RecvError::Closed) => None,
        }
    });
    let hello =
        futures_util::stream::once(async { Ok(Event::default().data(r#"{"type":"hello"}"#)) });
    Sse::new(hello.chain(stream))
        .keep_alive(KeepAlive::new().interval(std::time::Duration::from_secs(25)))
}
