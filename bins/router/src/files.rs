//! From a URL path to a file under a build's served directory, never outside it.

use std::path::{Path, PathBuf};

use weft_domain::never_served;

/// The files one build serves.
#[derive(Debug, Clone)]
pub(crate) struct Site {
    pub(crate) root: PathBuf,
    pub(crate) clean_urls: bool,
    /// Served from the checkout itself (no output directory): `.git`, `.env` and the rest of what Vercel
    /// never uploads are refused.
    pub(crate) checkout: bool,
}

impl Site {
    /// The file `url_path` names: a directory serves its `index.html`, and with clean URLs `/about` (or
    /// `/about/`, the form `trailingSlash: true` redirects to) serves `about.html`. `None` for anything
    /// missing, refused, or outside the root.
    pub(crate) fn resolve(&self, url_path: &str) -> Option<PathBuf> {
        resolve(&self.root, url_path, self.clean_urls, self.checkout)
    }
}

fn resolve(root: &Path, url_path: &str, clean_urls: bool, checkout: bool) -> Option<PathBuf> {
    let mut path = root.to_path_buf();
    for segment in url_path.split('/').filter(|s| !s.is_empty()) {
        let segment = decode(segment)?;
        if segment == "." || segment == ".." || segment.contains(['/', '\\', '\0']) {
            return None;
        }
        if checkout && never_served(&segment) {
            return None;
        }
        path.push(segment);
    }
    if path.is_dir() {
        let index = path.join("index.html");
        return index.is_file().then_some(index);
    }
    if path.is_file() {
        return Some(path);
    }
    // Appended, not swapped: `/v1.2` is `v1.2.html`, never `v1.html`.
    let mut html = path.into_os_string();
    html.push(".html");
    let html = PathBuf::from(html);
    (clean_urls && html.is_file()).then_some(html)
}

/// Percent-decodes one path segment; `None` if it is not valid UTF-8 or a `%` is malformed.
fn decode(segment: &str) -> Option<String> {
    let bytes = segment.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while let Some(&byte) = bytes.get(i) {
        if byte == b'%' {
            let hex = std::str::from_utf8(bytes.get(i + 1..i + 3)?).ok()?;
            out.push(u8::from_str_radix(hex, 16).ok()?);
            i += 3;
        } else {
            out.push(byte);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

pub(crate) fn content_type(path: &Path) -> &'static str {
    match path.extension().and_then(|e| e.to_str()).map(str::to_ascii_lowercase).as_deref() {
        Some("html" | "htm") => "text/html; charset=utf-8",
        Some("css") => "text/css; charset=utf-8",
        Some("js" | "mjs") => "text/javascript; charset=utf-8",
        Some("json" | "map") => "application/json",
        Some("txt") => "text/plain; charset=utf-8",
        Some("xml") => "application/xml",
        Some("svg") => "image/svg+xml",
        Some("png") => "image/png",
        Some("jpg" | "jpeg") => "image/jpeg",
        Some("gif") => "image/gif",
        Some("webp") => "image/webp",
        Some("avif") => "image/avif",
        Some("ico") => "image/x-icon",
        Some("woff2") => "font/woff2",
        Some("woff") => "font/woff",
        Some("wasm") => "application/wasm",
        Some("pdf") => "application/pdf",
        _ => "application/octet-stream",
    }
}

#[cfg(test)]
mod tests {
    use weft_testkit::TempDir;

    use super::*;

    fn site() -> TempDir {
        let dir = TempDir::new("router-files");
        std::fs::create_dir_all(dir.path().join("docs")).unwrap();
        for (path, text) in [
            ("index.html", "home"),
            ("about.html", "about"),
            ("docs/index.html", "docs"),
            ("a b.txt", "x"),
            ("v1.html", "v1"),
            ("v1.2.html", "v1.2"),
        ] {
            std::fs::write(dir.path().join(path), text).unwrap();
        }
        dir
    }

    #[test]
    fn serves_files_directories_and_clean_urls() {
        let dir = site();
        let root = dir.path();
        assert_eq!(resolve(root, "/", false, false), Some(root.join("index.html")));
        assert_eq!(resolve(root, "/docs/", false, false), Some(root.join("docs/index.html")));
        assert_eq!(resolve(root, "/about", true, false), Some(root.join("about.html")));
        assert_eq!(resolve(root, "/about/", true, false), Some(root.join("about.html")));
        assert_eq!(resolve(root, "/about", false, false), None);
        assert_eq!(resolve(root, "/v1.2", true, false), Some(root.join("v1.2.html")));
        assert_eq!(resolve(root, "/a%20b.txt", false, false), Some(root.join("a b.txt")));
    }

    #[test]
    fn never_leaves_the_served_directory() {
        let dir = site();
        for path in [
            "/../secret",
            "/docs/../../secret",
            "/%2e%2e/secret",
            "/docs%2f..%2f..%2fsecret",
            "/%zz",
            "/a\\b",
        ] {
            assert_eq!(resolve(dir.path(), path, true, false), None, "{path}");
        }
    }

    #[test]
    fn names_common_content_types() {
        assert_eq!(content_type(Path::new("app.JS")), "text/javascript; charset=utf-8");
        assert_eq!(content_type(Path::new("x.unknown")), "application/octet-stream");
    }
}
