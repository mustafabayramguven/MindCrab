//! Endpoints only the standalone DocsCrab binary needs: its note picker and
//! `base` blocks. The full MindCrab app has its own versions of these.

use axum::extract::{Query, State};
use axum::routing::{get, post};
use axum::{Json, Router};
use crab_core::{App, AppError};
use crab_formats::bases;
use crab_http::{ApiResult, BaseState, run};
use serde::Deserialize;
use serde_json::{Value, json};
use std::sync::Arc;

#[derive(Deserialize)]
pub struct PathQ {
    pub path: String,
}

pub fn routes(base: Arc<BaseState>) -> Router {
    Router::new()
        .route("/notes", get(notes))
        .route("/note", get(get_note))
        .route("/base", post(base_query))
        .with_state(base)
}

pub fn run_base_query(app: &App, spec: &bases::Spec) -> crab_core::AResult<bases::BaseResult> {
    let (metas, tags) = {
        let idx = app.idx();
        (idx.all_meta()?, idx.tags_by_path()?)
    };
    let folder = spec
        .from
        .as_deref()
        .map(|f| f.trim_matches('/'))
        .filter(|f| !f.is_empty())
        .map(|f| format!("{f}/"));
    let tag = spec
        .tag
        .as_deref()
        .map(|t| t.trim_start_matches('#').to_lowercase());
    let tag_prefix = tag.as_ref().map(|t| format!("{t}/"));
    let empty = Vec::new();
    let parsed: Vec<(String, String, serde_json::Map<String, Value>, i64)> = metas
        .into_iter()
        .filter(|(p, ..)| folder.as_ref().is_none_or(|f| p.starts_with(f.as_str())))
        .filter(|(p, ..)| {
            tag.as_ref().zip(tag_prefix.as_ref()).is_none_or(|(t, tp)| {
                tags.get(p)
                    .unwrap_or(&empty)
                    .iter()
                    .any(|x| x == t || x.starts_with(tp.as_str()))
            })
        })
        .map(|(p, t, fm, m, _)| (p, t, serde_json::from_str(&fm).unwrap_or_default(), m))
        .collect();
    let rows: Vec<bases::Row> = parsed
        .iter()
        .map(|(p, t, fm, m)| bases::Row {
            path: p,
            title: t,
            mtime: *m,
            tags: tags.get(p).unwrap_or(&empty),
            fm,
        })
        .collect();
    bases::run(spec, &rows).map_err(AppError::BadRequest)
}

async fn notes(State(st): State<Arc<BaseState>>) -> ApiResult<Json<Value>> {
    run(&st.app, |app| {
        Ok(Json(
            json!({ "notes": app.idx().list(None, false, 100_000)? }),
        ))
    })
    .await
}

async fn get_note(
    State(st): State<Arc<BaseState>>,
    Query(q): Query<PathQ>,
) -> ApiResult<Json<Value>> {
    run(&st.app, move |app| {
        let n = app.read_note(&q.path)?;
        let html = app.render(&n.path, &n.content)?;
        Ok(Json(json!({ "note": n, "html": html })))
    })
    .await
}

#[derive(Deserialize)]
struct BaseReq {
    spec: String,
}

async fn base_query(
    State(st): State<Arc<BaseState>>,
    Json(r): Json<BaseReq>,
) -> ApiResult<Json<Value>> {
    run(&st.app, move |app| {
        let spec = bases::parse_spec(&r.spec).map_err(AppError::BadRequest)?;
        Ok(Json(
            serde_json::to_value(run_base_query(app, &spec)?).unwrap(),
        ))
    })
    .await
}
