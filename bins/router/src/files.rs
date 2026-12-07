//! From a URL path to a file under a build's served directory, never outside it.
//!
//! The router runs as the user that can read the agent's settings and the server's keys, so a link a build leaves
//! that leads out of it (`public/x` to `/etc/weft/agent.env`, from its repository, its build command or its app) is
//! never followed out: `resolve` names only files whose real place is inside the build, and every read checks the file
//! it opened, so a link put in place after `resolve` looked is refused too. Links that stay inside, as package managers
//! make, are followed.

use std::fs::{File, Metadata, OpenOptions};
use std::io::Read;
use std::os::fd::AsRawFd;
use std::os::unix::fs::OpenOptionsExt;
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

    /// The bytes of `found`, a file `resolve` named, read only if the file opened is this build's own.
    pub(crate) async fn read(&self, found: &Path) -> Option<Vec<u8>> {
        read_within(&self.root, found).await
    }
}

/// The bytes of `found`, read only if the file opened is a plain file under `root`.
pub(crate) async fn read_within(root: &Path, found: &Path) -> Option<Vec<u8>> {
    let (root, found) = (root.to_owned(), found.to_owned());
    let read = tokio::task::spawn_blocking(move || {
        let (mut file, _) = open_within(&root, &found)?;
        let mut bytes = Vec::new();
        file.read_to_end(&mut bytes).ok()?;
        Some(bytes)
    });
    read.await.ok().flatten()
}

/// `found` opened, and what it is, when the file opened is a plain file under `root`: judged by where the kernel says
/// the open file is (`/proc/self/fd`), not by the path before it was opened. It never waits on a pipe a build left.
pub(crate) fn open_within(root: &Path, found: &Path) -> Option<(File, Metadata)> {
    let file =
        OpenOptions::new().read(true).custom_flags(libc::O_NONBLOCK | libc::O_CLOEXEC).open(found).ok()?;
    let opened = std::fs::read_link(format!("/proc/self/fd/{}", file.as_raw_fd())).ok()?;
    let meta = file.metadata().ok()?;
    (meta.is_file() && opened.starts_with(root.canonicalize().ok()?)).then_some((file, meta))
}

/// Whether `path`'s real place, every link on the way followed, is under `root`'s.
fn inside(root: &Path, path: &Path) -> bool {
    let (Ok(root), Ok(path)) = (root.canonicalize(), path.canonicalize()) else { return false };
    path.starts_with(root)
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
    let found = if path.is_dir() {
        let index = path.join("index.html");
        index.is_file().then_some(index)
    } else if path.is_file() {
        Some(path)
    } else {
        // Appended, not swapped: `/v1.2` is `v1.2.html`, never `v1.html`.
        let mut html = path.into_os_string();
        html.push(".html");
        let html = PathBuf::from(html);
        (clean_urls && html.is_file()).then_some(html)
    };
    found.filter(|found| inside(root, found))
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
    fn refuses_a_file_swapped_for_a_link_out_after_it_was_resolved() {
        let dir = site();
        let secret = TempDir::new("router-files-secret");
        std::fs::write(secret.path().join("agent.env"), "WEFT_AGENT_TOKEN=x").unwrap();
        let found = resolve(dir.path(), "/about", true, false).unwrap();
        assert!(open_within(dir.path(), &found).is_some());
        std::fs::remove_file(&found).unwrap();
        std::os::unix::fs::symlink(secret.path().join("agent.env"), &found).unwrap();
        assert!(open_within(dir.path(), &found).is_none(), "an app swapped a link in after resolve looked");
    }

    #[test]
    fn opens_a_pipe_a_build_left_without_waiting_and_refuses_it() {
        let dir = site();
        let pipe = dir.path().join("pipe.html");
        assert!(std::process::Command::new("mkfifo").arg(&pipe).status().unwrap().success());
        assert!(open_within(dir.path(), &pipe).is_none());
    }

    #[test]
    fn names_common_content_types() {
        assert_eq!(content_type(Path::new("app.JS")), "text/javascript; charset=utf-8");
        assert_eq!(content_type(Path::new("x.unknown")), "application/octet-stream");
    }
}
