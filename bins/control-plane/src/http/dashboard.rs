//! The dashboard's files (decision 0042): a static export of `web/dashboard`, served from `WEFT_DASHBOARD_DIR`
//! at every path the API does not answer. Hashed assets are cached for a year; pages are revalidated on every
//! visit, so a new release is seen at once. No page may be framed by another site.

use std::path::Path;

use axum::extract::State;
use axum::http::{HeaderValue, Method, StatusCode, Uri, header};
use axum::response::{Html, IntoResponse, Response};
use weft_contracts::ErrorCode;

use super::Failure;
use super::pages::page;
use crate::state::{AppState, Stores};

/// Assets whose names carry a hash of their content: never changed, so kept as long as a browser likes.
const IMMUTABLE: &str = "_next/static/";

/// Every request the API's routes do not take: a file of the dashboard's, or the API's own "no such route".
pub(super) async fn serve<S: Stores>(State(state): State<AppState<S>>, method: Method, uri: Uri) -> Response {
    let path = uri.path();
    if path == "/v1" || path.starts_with("/v1/") {
        return Failure::new(
            ErrorCode::NotFound,
            format!("no operation at {path}: `weft --help` lists them"),
        )
        .into_response();
    }
    if !matches!(method, Method::GET | Method::HEAD) {
        return StatusCode::METHOD_NOT_ALLOWED.into_response();
    }
    let Some(root) = &state.dashboard else { return not_installed(path) };
    let Some(relative) = relative(path) else { return not_found(root, &method).await };
    let response = match file(root, &relative).await {
        Some(found) => found,
        // `/project` is the folder `project/`, as the export writes it: there, keeping the query.
        None if !path.ends_with('/')
            && tokio::fs::metadata(root.join(&relative).join("index.html")).await.is_ok() =>
        {
            let query = uri.query().map(|q| format!("?{q}")).unwrap_or_default();
            return (StatusCode::PERMANENT_REDIRECT, [(header::LOCATION, format!("{path}/{query}"))])
                .into_response();
        }
        None => return not_found(root, &method).await,
    };
    if method == Method::HEAD {
        (response.0, response.1, ()).into_response()
    } else {
        response.into_response()
    }
}

type Found = (StatusCode, [(header::HeaderName, HeaderValue); 5], Vec<u8>);

/// The file at `relative` under `root`, with its type and how long it may be kept; a folder's `index.html`.
async fn file(root: &Path, relative: &str) -> Option<Found> {
    let mut on_disk = root.join(relative);
    if relative.is_empty() || relative.ends_with('/') {
        on_disk.push("index.html");
    }
    let bytes = tokio::fs::read(&on_disk).await.ok()?;
    Some((StatusCode::OK, headers(&on_disk, relative.starts_with(IMMUTABLE)), bytes))
}

fn headers(file: &Path, immutable: bool) -> [(header::HeaderName, HeaderValue); 5] {
    let kept = if immutable { "public, max-age=31536000, immutable" } else { "no-cache" };
    [
        (header::CONTENT_TYPE, HeaderValue::from_static(content_type(file))),
        (header::CACHE_CONTROL, HeaderValue::from_static(kept)),
        (header::X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff")),
        (header::CONTENT_SECURITY_POLICY, HeaderValue::from_static("frame-ancestors 'none'")),
        (header::REFERRER_POLICY, HeaderValue::from_static("same-origin")),
    ]
}

/// The dashboard's own "not found" page, or a plain one.
async fn not_found(root: &Path, method: &Method) -> Response {
    match file(root, "404.html").await {
        Some((_, headers, bytes)) if *method == Method::GET => {
            (StatusCode::NOT_FOUND, headers, bytes).into_response()
        }
        _ => StatusCode::NOT_FOUND.into_response(),
    }
}

fn not_installed(path: &str) -> Response {
    if path != "/" {
        return StatusCode::NOT_FOUND.into_response();
    }
    let body = "<p>This control plane serves its API. Its dashboard is not installed: its operator points \
                <code>WEFT_DASHBOARD_DIR</code> at the dashboard's files (the release's <code>dashboard</code> \
                folder).</p><p>The command line does everything the dashboard does: <code>weft login</code>.</p>";
    (StatusCode::OK, Html(page("Weft", body))).into_response()
}

/// The path under the dashboard's folder, if every segment is a plain name: never `..`, a hidden file, an
/// escaped character or a separator of another system.
fn relative(path: &str) -> Option<String> {
    let relative = path.strip_prefix('/').filter(|rest| !rest.starts_with('/'))?;
    let plain = |segment: &str| {
        !segment.starts_with('.')
            && segment
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | '~' | '@' | '+' | '='))
    };
    let (folders, last) = relative.rsplit_once('/').unwrap_or(("", relative));
    let folders_plain = folders.is_empty() || folders.split('/').all(|s| !s.is_empty() && plain(s));
    (folders_plain && (last.is_empty() || plain(last))).then(|| relative.to_owned())
}

fn content_type(file: &Path) -> &'static str {
    match file.extension().and_then(|e| e.to_str()).unwrap_or_default() {
        "html" => "text/html; charset=utf-8",
        "js" | "mjs" => "text/javascript; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "json" | "map" => "application/json",
        "txt" => "text/plain; charset=utf-8",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "ico" => "image/x-icon",
        "webp" => "image/webp",
        "woff2" => "font/woff2",
        "webmanifest" => "application/manifest+json",
        _ => "application/octet-stream",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn takes_only_plain_names_under_the_folder() {
        assert_eq!(relative("/").as_deref(), Some(""));
        assert_eq!(relative("/project/").as_deref(), Some("project/"));
        assert_eq!(
            relative("/_next/static/chunks/app-1a2b.js").as_deref(),
            Some("_next/static/chunks/app-1a2b.js")
        );
        for refused in
            ["/../etc/passwd", "/a/../../b", "/.env", "/a/.git/config", "/a%2f..", "/a\\b", "//etc", "/a//b"]
        {
            assert_eq!(relative(refused), None, "{refused}");
        }
    }
}
