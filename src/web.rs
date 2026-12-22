use axum::extract::Request;
use axum::http::header::{CACHE_CONTROL, CONTENT_TYPE};
use axum::http::{HeaderName, HeaderValue, StatusCode};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};

const INDEX_HTML: &[u8] = include_bytes!("../web/dist/index.html");
const APP_JS: &[u8] = include_bytes!("../web/dist/app.js");
const APP_CSS: &[u8] = include_bytes!("../web/dist/app.css");
const FAVICON: &[u8] = include_bytes!("../web/dist/favicon.svg");
const ROBOTO_400: &[u8] = include_bytes!("../web/dist/fonts/roboto-400.woff2");
const ROBOTO_500: &[u8] = include_bytes!("../web/dist/fonts/roboto-500.woff2");

const CSP: &str = "default-src 'self'; img-src 'self' data: blob:; media-src 'self' blob:; connect-src 'self'; \
     font-src 'self'; style-src 'self'; script-src 'self'; object-src 'none'; frame-ancestors 'none'; base-uri 'none'; form-action 'self'";

/// Files opened straight from /dav in a browser get an origin of their own and can't run scripts, so a
/// shared HTML file can't act as the person looking at it.
const DAV_CSP: &str = "sandbox; default-src 'none'; frame-ancestors 'none'";

fn asset(body: &'static [u8], content_type: &'static str, cache: &'static str) -> Response {
    (
        [
            (CONTENT_TYPE, HeaderValue::from_static(content_type)),
            (CACHE_CONTROL, HeaderValue::from_static(cache)),
        ],
        body,
    )
        .into_response()
}

pub async fn static_file(req: Request) -> Response {
    const REVALIDATE: &str = "no-cache";
    // Browsers keep these for a week: a new icon needs a new `?v=` in index.html and styles.css.
    const LONG: &str = "public, max-age=604800";
    match req.uri().path() {
        "/app.js" => asset(APP_JS, "text/javascript; charset=utf-8", REVALIDATE),
        "/app.css" => asset(APP_CSS, "text/css; charset=utf-8", REVALIDATE),
        "/favicon.svg" => asset(FAVICON, "image/svg+xml", LONG),
        "/fonts/roboto-400.woff2" => asset(ROBOTO_400, "font/woff2", LONG),
        "/fonts/roboto-500.woff2" => asset(ROBOTO_500, "font/woff2", LONG),
        p if p.starts_with("/api/") => StatusCode::NOT_FOUND.into_response(),
        p if p.starts_with("/s/") => asset(INDEX_HTML, "text/html; charset=utf-8", "no-store"),
        _ => asset(INDEX_HTML, "text/html; charset=utf-8", REVALIDATE),
    }
}

pub async fn security_headers(req: Request, next: Next) -> Response {
    let path = req.uri().path();
    let is_api = path.starts_with("/api/");
    let csp = if path == "/dav" || path.starts_with("/dav/") {
        DAV_CSP
    } else {
        CSP
    };
    let is_link = path.starts_with("/s/") || path.starts_with("/api/v1/s/");
    let mut response = next.run(req).await;
    let h = response.headers_mut();
    let set = |h: &mut axum::http::HeaderMap, name: &'static str, value: &'static str| {
        h.insert(
            HeaderName::from_static(name),
            HeaderValue::from_static(value),
        );
    };
    set(h, "content-security-policy", csp);
    set(h, "x-content-type-options", "nosniff");
    set(h, "x-frame-options", "DENY");
    set(h, "referrer-policy", "no-referrer");
    set(h, "cross-origin-opener-policy", "same-origin");
    set(h, "cross-origin-resource-policy", "same-origin");
    set(
        h,
        "permissions-policy",
        "camera=(), microphone=(), geolocation=(), interest-cohort=()",
    );
    set(h, "strict-transport-security", "max-age=31536000");
    if is_link {
        set(h, "x-robots-tag", "noindex, nofollow");
    }
    if is_api && !h.contains_key(CACHE_CONTROL) {
        set(h, "cache-control", "no-store");
    }
    response
}
