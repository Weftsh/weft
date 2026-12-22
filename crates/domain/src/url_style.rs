//! Vercel's `cleanUrls` and `trailingSlash`: the canonical form of a path, which every other form redirects
//! to with a 308 before any of the deploy's own redirects run. Mirrors the routes `@vercel/routing-utils`
//! generates for these keys, in the same order:
//!
//! - `cleanUrls`: `/a/index`, `/a/index.html` and `/a.html` (each with or without a trailing slash) go to
//!   `/a`, or `/a/` when `trailingSlash` is true; `/index` and `/index.html` go to `/`.
//! - `trailingSlash: true`: a path whose last segment has no dot gains a slash; a file path (`/logo.png/`)
//!   loses one; `/.well-known` is left alone.
//! - `trailingSlash: false`: a trailing slash is dropped (never from `/` itself).

use crate::CanonicalPath;
use crate::deploy_spec::UrlStyle;

/// Where `path` redirects to under `style`, or `None` if it is already canonical: always a path on the site, for a
/// `CanonicalPath` starts with one slash (`//evil.example/index` is `/evil.example/index`).
pub fn canonical_path(path: &CanonicalPath, style: &UrlStyle) -> Option<String> {
    let inner = path.as_str().strip_prefix('/')?;
    if style.clean_urls
        && let Some(location) = clean(inner, style.trailing_slash == Some(true))
    {
        return Some(location);
    }
    match style.trailing_slash {
        Some(true) => add_slash(inner),
        Some(false) => inner.strip_suffix('/').map(|rest| format!("/{rest}")),
        None => None,
    }
}

/// `cleanUrls`: the index and `.html` forms of a page.
fn clean(inner: &str, slash: bool) -> Option<String> {
    let page = |base: &str| match (base.is_empty(), slash) {
        (true, _) => "/".to_owned(),
        (false, true) => format!("/{base}/"),
        (false, false) => format!("/{base}"),
    };
    let trimmed = inner.strip_suffix('/').unwrap_or(inner);
    for index in ["index.html", "index"] {
        if trimmed == index {
            return Some(page(""));
        }
        if let Some(dir) = trimmed.strip_suffix(index).and_then(|d| d.strip_suffix('/'))
            && !dir.is_empty()
        {
            return Some(page(dir));
        }
    }
    trimmed.strip_suffix(".html").map(page)
}

/// `trailingSlash: true`: pages end in a slash, files do not.
fn add_slash(inner: &str) -> Option<String> {
    if inner == ".well-known" || inner.starts_with(".well-known/") {
        return None;
    }
    match inner.strip_suffix('/') {
        Some(file) if last(file).is_some_and(has_extension) => Some(format!("/{file}")),
        None if last(inner).is_some_and(|last| !last.contains('.')) => Some(format!("/{inner}/")),
        _ => None,
    }
}

/// The last segment of a path, or `None` for the root.
fn last(path: &str) -> Option<&str> {
    path.rsplit('/').next().filter(|segment| !segment.is_empty())
}

/// Whether a segment ends in an extension, as `[^/]+\.\w+` matches it: something, a dot, then word
/// characters to the end.
fn has_extension(segment: &str) -> bool {
    segment.rfind('.').is_some_and(|dot| {
        let extension = segment.get(dot + 1..).unwrap_or("");
        dot > 0 && !extension.is_empty() && extension.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
    })
}

#[cfg(test)]
#[path = "url_style_tests.rs"]
mod tests;
