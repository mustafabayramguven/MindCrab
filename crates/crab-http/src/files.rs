//! Serving vault files over HTTP: one implementation for every app.

use crate::{ApiError, ApiResult, Host, run};
use axum::body::{Body, Bytes};
use axum::extract::{Path, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use crab_core::{AResult, App, AppError};
use std::sync::Arc;
use tokio::io::{AsyncReadExt, AsyncSeekExt};

/// Files up to this size are read in one go; bigger ones are streamed from disk.
const STREAM_ABOVE: u64 = 256 << 10;

/// Absolute path and size of a vault file, refusing anything a symlink would take
/// outside the vault.
pub fn vault_file(app: &App, path: &str) -> AResult<(std::path::PathBuf, u64)> {
    let clean =
        crab_core::vault::Vault::clean(path).map_err(|e| AppError::BadRequest(e.to_string()))?;
    let missing = || AppError::NotFound(format!("file not found: {clean}"));
    let real = app
        .vault
        .io_path(&clean)
        .and_then(|p| Ok(p.canonicalize()?))
        .map_err(|_| missing())?;
    let meta = std::fs::metadata(&real).map_err(|_| missing())?;
    if !meta.is_file() {
        return Err(missing());
    }
    Ok((real, meta.len()))
}

#[derive(Debug, PartialEq)]
pub enum ByteRange {
    Whole,
    /// Inclusive first and last byte.
    Part(u64, u64),
    Unsatisfiable,
}

/// Parses a `Range` header against a file of `size` bytes. Only a single `bytes=` range is
/// honoured (what media players and PDF viewers send); anything else gets the whole
/// file, which RFC 9110 allows.
pub fn byte_range(spec: Option<&str>, size: u64) -> ByteRange {
    let Some(spec) = spec.map(str::trim) else {
        return ByteRange::Whole;
    };
    let Some(set) = spec
        .get(..6)
        .filter(|unit| unit.eq_ignore_ascii_case("bytes="))
        .map(|_| &spec[6..])
    else {
        return ByteRange::Whole;
    };
    let Some((a, b)) = set.split_once('-').filter(|_| !set.contains(',')) else {
        return ByteRange::Whole;
    };
    let (a, b) = (a.trim(), b.trim());
    if a.is_empty() {
        // Suffix range: the last `n` bytes.
        return match b.parse::<u64>() {
            Ok(0) => ByteRange::Unsatisfiable,
            Ok(_) if size == 0 => ByteRange::Unsatisfiable,
            Ok(n) => ByteRange::Part(size.saturating_sub(n), size - 1),
            Err(_) => ByteRange::Whole,
        };
    }
    let Ok(start) = a.parse::<u64>() else {
        return ByteRange::Whole;
    };
    let end = match b {
        "" => u64::MAX,
        b => match b.parse::<u64>() {
            Ok(e) if e >= start => e,
            _ => return ByteRange::Whole,
        },
    };
    if start >= size {
        return ByteRange::Unsatisfiable;
    }
    ByteRange::Part(start, end.min(size - 1))
}

enum FileBody {
    Memory(Bytes),
    Disk(tokio::fs::File),
}

/// `GET /api/file/{*path}`: a vault file, streamed when big, with `Range` support. SVG and
/// HTML are sandboxed and anything that can't be shown inline safely is an attachment.
pub async fn file<S: Host>(
    State(st): State<Arc<S>>,
    Path(path): Path<String>,
    headers: HeaderMap,
) -> ApiResult<Response> {
    serve_file(st.core(), path, &headers).await
}

/// [`file`] for a handler that has already decided the caller may have `path`.
pub async fn serve_file(app: &Arc<App>, path: String, headers: &HeaderMap) -> ApiResult<Response> {
    let p = path.clone();
    let (abs, size) = run(app, move |app| vault_file(app, &p)).await?;
    let io_err = |e: std::io::Error| ApiError(StatusCode::INTERNAL_SERVER_ERROR, e.to_string());
    let (source, size) = if size <= STREAM_ABOVE {
        let p = path.clone();
        let bytes = Bytes::from(run(app, move |app| app.read_file(&p)).await?);
        let n = bytes.len() as u64;
        (FileBody::Memory(bytes), n)
    } else {
        let f = tokio::fs::File::open(&abs).await.map_err(io_err)?;
        (FileBody::Disk(f), size)
    };
    // A conditional range (`If-Range`) cannot match: we send no validators.
    let range = headers
        .get(header::RANGE)
        .filter(|_| !headers.contains_key(header::IF_RANGE))
        .and_then(|v| v.to_str().ok());
    let (start, len, partial) = match byte_range(range, size) {
        ByteRange::Whole => (0, size, false),
        ByteRange::Part(a, b) => (a, b - a + 1, true),
        ByteRange::Unsatisfiable => {
            let mut r = StatusCode::RANGE_NOT_SATISFIABLE.into_response();
            r.headers_mut().insert(
                header::CONTENT_RANGE,
                HeaderValue::from_str(&format!("bytes */{size}")).expect("ascii"),
            );
            return Ok(r);
        }
    };
    let body = match source {
        FileBody::Memory(b) => Body::from(b.slice(start as usize..(start + len) as usize)),
        FileBody::Disk(mut f) => {
            if start > 0 {
                f.seek(std::io::SeekFrom::Start(start))
                    .await
                    .map_err(io_err)?;
            }
            Body::from_stream(tokio_util::io::ReaderStream::with_capacity(
                f.take(len),
                64 << 10,
            ))
        }
    };
    let mime = mime_guess::from_path(&path).first_or_octet_stream();
    let mut resp = Response::new(body);
    let h = resp.headers_mut();
    h.insert(header::ACCEPT_RANGES, HeaderValue::from_static("bytes"));
    h.insert(header::CONTENT_LENGTH, HeaderValue::from(len));
    if partial {
        // A 206 also keeps the compression layer away from media streams.
        h.insert(
            header::CONTENT_RANGE,
            HeaderValue::from_str(&format!("bytes {start}-{}/{size}", start + len - 1))
                .expect("ascii"),
        );
    }
    // SVG and HTML could run scripts when opened directly; sandbox them.
    h.insert(
        header::CONTENT_SECURITY_POLICY,
        HeaderValue::from_static(
            "default-src 'none'; img-src 'self' data:; style-src 'unsafe-inline'; sandbox",
        ),
    );
    h.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    let safe_inline = mime.type_() == "image"
        || mime.essence_str() == "application/pdf"
        || mime.type_() == "audio"
        || mime.type_() == "video";
    let ct = if mime.essence_str() == "text/html" {
        "text/plain; charset=utf-8".to_string()
    } else {
        mime.to_string()
    };
    h.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_str(&ct).unwrap_or(HeaderValue::from_static("application/octet-stream")),
    );
    if !safe_inline {
        h.insert(
            header::CONTENT_DISPOSITION,
            HeaderValue::from_static("attachment"),
        );
    }
    h.insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("private, max-age=300"),
    );
    if partial {
        *resp.status_mut() = StatusCode::PARTIAL_CONTENT;
    }
    Ok(resp)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn byte_ranges() {
        use ByteRange::*;
        assert_eq!(byte_range(None, 10), Whole);
        assert_eq!(byte_range(Some("bytes=0-"), 10), Part(0, 9));
        assert_eq!(byte_range(Some("bytes=2-4"), 10), Part(2, 4));
        assert_eq!(byte_range(Some("bytes=5-100"), 10), Part(5, 9));
        assert_eq!(byte_range(Some("bytes=-3"), 10), Part(7, 9));
        assert_eq!(byte_range(Some("bytes=-30"), 10), Part(0, 9));
        assert_eq!(byte_range(Some("bytes=10-"), 10), Unsatisfiable);
        assert_eq!(byte_range(Some("bytes=-0"), 10), Unsatisfiable);
        assert_eq!(byte_range(Some("bytes=0-1,4-5"), 10), Whole);
        assert_eq!(byte_range(Some("bytes=4-2"), 10), Whole);
        assert_eq!(byte_range(Some("items=0-1"), 10), Whole);
        assert_eq!(byte_range(Some("bytes=x-"), 10), Whole);
    }
}
