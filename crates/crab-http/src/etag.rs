use crate::BaseState;
use crate::error::run;
use axum::body::Body;
use axum::extract::{Request, State};
use axum::http::{HeaderValue, StatusCode, header};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use crab_core::{AResult, App};
use std::sync::Arc;

/// Largest JSON body the ETag layer buffers; bigger responses pass through untouched.
const ETAG_MAX: u64 = 32 << 20;

/// Index generation: rows
/// written through the index connection (`total_changes`), commits made by any other
/// connection (`data_version`), and the `.mcpignore` mtime (it decides what is hidden).
pub type Gen = (u64, i64, Option<std::time::SystemTime>);

fn index_gen(app: &App) -> AResult<Gen> {
    let idx = app.idx();
    let version: i64 = idx
        .conn
        .query_row("PRAGMA data_version", [], |r| r.get(0))
        .map_err(anyhow::Error::from)?;
    let changes = idx.conn.total_changes();
    drop(idx);
    let ignore = std::fs::metadata(app.vault.root().join(".mcpignore"))
        .and_then(|m| m.modified())
        .ok();
    Ok((changes, version, ignore))
}

fn etag_matches(inm: Option<&HeaderValue>, tag: &HeaderValue) -> bool {
    inm.is_some_and(|v| {
        v.as_bytes()
            .split(|b| *b == b',')
            .any(|t| t.trim_ascii() == tag.as_bytes())
    })
}

fn not_modified(tag: HeaderValue) -> Response {
    let mut r = StatusCode::NOT_MODIFIED.into_response();
    r.headers_mut().insert(header::ETAG, tag);
    r.headers_mut().insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("private, no-cache"),
    );
    r
}

/// Weak ETag over the JSON body for GET requests, answering 304 when the client already
/// has it — the UI polls the tree and tags, which rarely change. For `gen_routes` (lists
/// that depend on the index and `.mcpignore` alone) a 304 is answered from the index
/// generation, without running the query.
pub async fn etag_middleware(
    State((st, gen_routes)): State<(Arc<BaseState>, &'static [&'static str])>,
    req: Request,
    next: Next,
) -> Response {
    if req.method() != axum::http::Method::GET {
        return next.run(req).await;
    }
    let inm = req.headers().get(header::IF_NONE_MATCH).cloned();
    let path = req.uri().path();
    let trimmed = path.strip_prefix("/api").unwrap_or(path);
    // With a query the same path may answer differently, so no shortcut then.
    let route = gen_routes
        .iter()
        .copied()
        .find(|r| *r == trimmed && req.uri().query().is_none());
    // Read before the handler runs: a write racing the query then only costs a miss.
    let generation = match route {
        Some(_) => run(&st.app, index_gen).await.ok(),
        None => None,
    };
    if let (Some(r), Some(g)) = (route, generation.as_ref()) {
        let known = st
            .list_tags
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .get(r)
            .filter(|(at, _)| at == g)
            .map(|(_, tag)| tag.clone());
        if let Some(tag) = known
            && etag_matches(inm.as_ref(), &tag)
        {
            return not_modified(tag);
        }
    }
    let res = next.run(req).await;
    let json = res
        .headers()
        .get(header::CONTENT_TYPE)
        .is_some_and(|v| v.as_bytes().starts_with(b"application/json"));
    let small = axum::body::HttpBody::size_hint(res.body())
        .upper()
        .is_some_and(|n| n <= ETAG_MAX);
    if res.status() != StatusCode::OK || !json || !small || res.headers().contains_key(header::ETAG)
    {
        return res;
    }
    let (mut parts, body) = res.into_parts();
    let Ok(bytes) = axum::body::to_bytes(body, ETAG_MAX as usize).await else {
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    };
    let tag = {
        use sha2::{Digest, Sha256};
        format!("W/\"{}\"", hex::encode(&Sha256::digest(&bytes)[..12]))
    };
    let tag = HeaderValue::from_str(&tag).expect("hex etag");
    if let (Some(r), Some(g)) = (route, generation) {
        st.list_tags
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .insert(r, (g, tag.clone()));
    }
    if etag_matches(inm.as_ref(), &tag) {
        return not_modified(tag);
    }
    parts.headers.insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("private, no-cache"),
    );
    parts.headers.insert(header::ETAG, tag);
    Response::from_parts(parts, Body::from(bytes))
}
