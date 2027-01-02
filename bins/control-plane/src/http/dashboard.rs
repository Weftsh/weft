//! The dashboard's files (decision 0042): a static export of `web/dashboard`, served from `WEFT_DASHBOARD_DIR`
//! at every path the API does not answer. Hashed assets are cached for a year; pages are revalidated on every
//! visit, so a new release is seen at once, and answered with 304 when unchanged. The Brotli or gzip copy its
//! build writes beside each file is sent to a browser that takes it. No page may be framed by another site, and each
//! runs only the inline scripts it was built with (decision 0120).

use std::path::Path;

use axum::body::Body;
use axum::extract::State;
use axum::http::{HeaderMap, HeaderValue, Method, StatusCode, Uri, header};
use axum::response::{IntoResponse, Response};
use weft_contracts::{Domains, ErrorCode};
use weft_domain::negotiation::{file_tag, has_already, takes_encoding};

use super::Failure;
use super::page_policy::{NOT_A_PAGE, OnDisk};
use super::pages::page;
use crate::state::{AppState, Stores};

/// Assets whose names carry a hash of their content: never changed, so kept as long as a browser likes.
const IMMUTABLE: &str = "_next/static/";

/// Every request the API's routes do not take: a file of the dashboard's, or the API's own "no such route".
pub(super) async fn serve<S: Stores>(
    State(state): State<AppState<S>>,
    method: Method,
    uri: Uri,
    asked: HeaderMap,
) -> Response {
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
    let domains = &state.domains;
    let analytics = state.analytics_origin.as_deref();
    let Some(relative) = relative(path) else { return not_found(root, &method, domains, analytics).await };
    let response = match file(root, &relative, &asked, domains, analytics).await {
        Some(found) => found,
        // `/project` is the folder `project/`, as the export writes it: there, keeping the query.
        None if !path.ends_with('/')
            && tokio::fs::metadata(root.join(&relative).join("index.html")).await.is_ok() =>
        {
            let query = uri.query().map(|q| format!("?{q}")).unwrap_or_default();
            return (StatusCode::PERMANENT_REDIRECT, [(header::LOCATION, format!("{path}/{query}"))])
                .into_response();
        }
        None => return not_found(root, &method, domains, analytics).await,
    };
    if method == Method::HEAD {
        let (parts, _) = response.into_parts();
        Response::from_parts(parts, Body::empty())
    } else {
        response
    }
}

/// The copies the dashboard's build writes beside each file, best first, with the `Content-Encoding` each is.
const COPIES: [(&str, &str); 2] = [("br", "br"), ("gz", "gzip")];

/// The file at `relative` under `root` (a folder's `index.html`), as the browser asked: a compressed copy when
/// it takes one, and `304` when its `If-None-Match` names the copy it would be sent.
async fn file(
    root: &Path,
    relative: &str,
    asked: &HeaderMap,
    domains: &Domains,
    analytics: Option<&str>,
) -> Option<Response> {
    let mut on_disk = root.join(relative);
    if relative.is_empty() || relative.ends_with('/') {
        on_disk.push("index.html");
    }
    // A copy is sent in place of its file, never by its own name.
    if COPIES.iter().any(|(extension, _)| on_disk.extension().is_some_and(|e| e == *extension)) {
        return None;
    }
    let accepts: Vec<&str> =
        asked.get_all(header::ACCEPT_ENCODING).iter().filter_map(|v| v.to_str().ok()).collect();
    let mut sent = None;
    for (extension, encoding) in
        COPIES.iter().filter(|(_, encoding)| takes_encoding(accepts.iter().copied(), encoding))
    {
        let copy = on_disk.with_file_name(format!("{}.{extension}", on_disk.file_name()?.to_str()?));
        if let Some(found) = metadata(&copy).await {
            sent = Some((copy, found, Some(*encoding)));
            break;
        }
    }
    let (path, found, encoding) = match sent {
        Some(sent) => sent,
        None => {
            let found = metadata(&on_disk).await?;
            (on_disk.clone(), found, None)
        }
    };
    // A page's policy is read from the page itself, whichever copy of it is sent, and on a 304 too.
    let plain =
        if content_type(&on_disk).starts_with("text/html") { OnDisk::read(&on_disk).await } else { None };
    let policy =
        plain.as_ref().map_or(HeaderValue::from_static(NOT_A_PAGE), |page| page.policy(domains, analytics));
    let mut headers = headers(&on_disk, relative.starts_with(IMMUTABLE), policy);
    headers.insert(header::VARY, HeaderValue::from_static("Accept-Encoding"));
    if let Some(encoding) = encoding {
        headers.insert(header::CONTENT_ENCODING, HeaderValue::from_static(encoding));
    }
    let written = found.modified().ok().and_then(|at| at.duration_since(std::time::UNIX_EPOCH).ok());
    let tag = file_tag(found.len(), written.map_or(0, |since| since.as_nanos()), encoding);
    let unchanged = asked
        .get(header::IF_NONE_MATCH)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|names| has_already(names, &tag));
    if let Ok(value) = HeaderValue::from_str(&tag) {
        headers.insert(header::ETAG, value);
    }
    if unchanged {
        return Some((StatusCode::NOT_MODIFIED, headers).into_response());
    }
    let bytes = match plain {
        Some(page) if encoding.is_none() => page.into_bytes(),
        _ => tokio::fs::read(&path).await.ok()?,
    };
    Some((StatusCode::OK, headers, bytes).into_response())
}

/// The dashboard's own page at `path`, as `/project/`, or none: an address typed wrong can hold anything.
pub(crate) async fn page_at(root: Option<&Path>, path: &str) -> Option<String> {
    let relative = relative(path)?;
    let page = relative.trim_end_matches('/');
    metadata(&root?.join(page).join("index.html")).await?;
    Some(if page.is_empty() { "/".to_owned() } else { format!("/{page}/") })
}

async fn metadata(path: &Path) -> Option<std::fs::Metadata> {
    tokio::fs::metadata(path).await.ok().filter(std::fs::Metadata::is_file)
}

fn headers(file: &Path, immutable: bool, policy: HeaderValue) -> HeaderMap {
    let kept = if immutable { "public, max-age=31536000, immutable" } else { "no-cache" };
    HeaderMap::from_iter([
        (header::CONTENT_TYPE, HeaderValue::from_static(content_type(file))),
        (header::CACHE_CONTROL, HeaderValue::from_static(kept)),
        (header::X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff")),
        (header::CONTENT_SECURITY_POLICY, policy),
        (header::REFERRER_POLICY, HeaderValue::from_static("same-origin")),
    ])
}

/// The dashboard's own "not found" page, or a plain one.
async fn not_found(root: &Path, method: &Method, domains: &Domains, analytics: Option<&str>) -> Response {
    let page = root.join("404.html");
    match OnDisk::read(&page).await {
        Some(found) if *method == Method::GET => {
            let headers = headers(&page, false, found.policy(domains, analytics));
            (StatusCode::NOT_FOUND, headers, found.into_bytes()).into_response()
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
    (StatusCode::OK, page("Weft", body)).into_response()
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
