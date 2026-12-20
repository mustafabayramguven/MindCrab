use axum::Router;
use axum::body::Body;
use axum::extract::Path;
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use rust_embed::{EmbeddedFile, RustEmbed};
use sha2::{Digest, Sha256};

#[derive(RustEmbed)]
#[folder = "../../web-shared/"]
pub struct SharedAssets;

pub const CSP: &str = "default-src 'self'; img-src 'self' data: blob: https:; media-src 'self' https:; \
style-src 'self' 'unsafe-inline'; script-src 'self'; font-src 'self' data:; connect-src 'self'; \
frame-src 'self' https:; frame-ancestors 'none'; base-uri 'none'; form-action 'self'";

fn mime_for(path: &str) -> &'static str {
    let p = path.trim_end_matches(".gz");
    match p.rsplit('.').next().unwrap_or("") {
        "js" => "text/javascript; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "html" => "text/html; charset=utf-8",
        "svg" => "image/svg+xml",
        "webmanifest" => "application/manifest+json",
        "woff2" => "font/woff2",
        "json" => "application/json",
        "png" => "image/png",
        _ => "application/octet-stream",
    }
}

fn not_modified(req: &HeaderMap, tag: &HeaderValue) -> bool {
    req.get(header::IF_NONE_MATCH).is_some_and(|v| {
        v.as_bytes()
            .split(|b| *b == b',')
            .any(|t| t.trim_ascii() == tag.as_bytes())
    })
}

fn get_file<A: RustEmbed>(path: &str) -> Option<(EmbeddedFile, bool)> {
    if let Some(f) = A::get(&format!("{path}.gz")) {
        return Some((f, true));
    }
    if let Some(f) = A::get(path) {
        return Some((f, false));
    }
    if let Some(f) = SharedAssets::get(&format!("{path}.gz")) {
        return Some((f, true));
    }
    SharedAssets::get(path).map(|f| (f, false))
}

pub fn version<A: RustEmbed>() -> String {
    let mut h = Sha256::new();
    let mut names: Vec<_> = A::iter().collect();
    names.sort();
    for n in names {
        h.update(n.as_bytes());
        if let Some(f) = A::get(&n) {
            h.update(f.metadata.sha256_hash());
        }
    }
    let mut shared: Vec<_> = SharedAssets::iter().collect();
    shared.sort();
    for n in shared {
        h.update(n.as_bytes());
        if let Some(f) = SharedAssets::get(&n) {
            h.update(f.metadata.sha256_hash());
        }
    }
    hex::encode(&h.finalize()[..6])
}

pub fn serve_asset<A: RustEmbed>(path: &str, req: &HeaderMap) -> Response {
    let Some((file, gz)) = get_file::<A>(path) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let tag = HeaderValue::from_str(&format!(
        "\"{}\"",
        hex::encode(&file.metadata.sha256_hash()[..12])
    ))
    .expect("hex etag");
    let long = path.starts_with("fonts/") || path.starts_with("vendor/");
    let cache = HeaderValue::from_static(if long {
        "public, max-age=604800"
    } else {
        "no-cache"
    });
    if not_modified(req, &tag) {
        let mut r = StatusCode::NOT_MODIFIED.into_response();
        r.headers_mut().insert(header::ETAG, tag);
        r.headers_mut().insert(header::CACHE_CONTROL, cache);
        return r;
    }
    let mut r = Response::new(Body::from(file.data));
    let h = r.headers_mut();
    h.insert(header::ETAG, tag);
    h.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static(mime_for(path)),
    );
    h.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    h.insert(header::CACHE_CONTROL, cache);
    if gz {
        h.insert(header::CONTENT_ENCODING, HeaderValue::from_static("gzip"));
    }
    r
}

pub fn index_response<A: RustEmbed>(req: &HeaderMap) -> Response {
    let mut r = serve_asset::<A>("index.html", req);
    let h = r.headers_mut();
    h.insert(
        header::CONTENT_SECURITY_POLICY,
        HeaderValue::from_static(CSP),
    );
    h.insert(
        header::REFERRER_POLICY,
        HeaderValue::from_static("no-referrer"),
    );
    h.insert("x-frame-options", HeaderValue::from_static("DENY"));
    r
}

/// Mounts embedded static UI assets (`index.html`, optional `sw.js`, optional `frame.html`,
/// and fallback to `web-shared/`).
pub fn routes<A: RustEmbed + Send + Sync + 'static>() -> Router {
    let ver = version::<A>();
    let sw_body = A::get("sw.js").map(|f| {
        String::from_utf8_lossy(&f.data)
            .into_owned()
            .replace("__VERSION__", &ver)
    });
    let ver_clone = ver.clone();

    let mut r = Router::new()
        .route("/", get(|h: HeaderMap| async move { index_response::<A>(&h) }))
        .route(
            "/frame.html",
            get(|req: HeaderMap| async move {
                let mut resp = serve_asset::<A>("frame.html", &req);
                if resp.status() == StatusCode::OK {
                    let h = resp.headers_mut();
                    h.insert(
                        header::CONTENT_SECURITY_POLICY,
                        HeaderValue::from_static(
                            "sandbox allow-scripts allow-popups allow-popups-to-escape-sandbox allow-forms allow-modals; \
                             default-src * data: blob: 'unsafe-inline' 'unsafe-eval'; frame-ancestors 'self'",
                        ),
                    );
                    h.insert(header::REFERRER_POLICY, HeaderValue::from_static("no-referrer"));
                }
                resp
            }),
        );

    if let Some(body) = sw_body {
        r = r.route(
            "/sw.js",
            get(move |req: HeaderMap| {
                let body = body.clone();
                let ver = ver_clone.clone();
                async move {
                    let tag = HeaderValue::from_str(&format!("\"sw-{ver}\"")).expect("etag");
                    if not_modified(&req, &tag) {
                        let mut resp = StatusCode::NOT_MODIFIED.into_response();
                        resp.headers_mut().insert(header::ETAG, tag);
                        return resp;
                    }
                    let mut resp = Response::new(Body::from(body));
                    let h = resp.headers_mut();
                    h.insert(header::ETAG, tag);
                    h.insert(
                        header::CONTENT_TYPE,
                        HeaderValue::from_static("text/javascript; charset=utf-8"),
                    );
                    h.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-cache"));
                    h.insert("service-worker-allowed", HeaderValue::from_static("/"));
                    resp
                }
            }),
        );
    }

    r.route(
        "/{*path}",
        get(|Path(p): Path<String>, h: HeaderMap| async move {
            if p.contains("..") || p == "sw.js" || p == "index.html" || p == "frame.html" {
                return StatusCode::NOT_FOUND.into_response();
            }
            serve_asset::<A>(&p, &h)
        }),
    )
}
