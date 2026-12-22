//! From a URL path to a file under a build's served directory, never outside it. The path is read in the one spelling
//! the routes in front of the files read it in (`CanonicalPath`), so no file is found by a spelling they did not judge.
//!
//! `resolve` names only files whose real place is inside the build, and every read checks the file it opened, both
//! through `BuildRoot`: a link out of the build is never followed, whatever it stands for.

use std::path::{Path, PathBuf};

use weft_domain::{ApiRuntime, CanonicalPath, never_served, platform_file};

use crate::build_root::BuildRoot;
use crate::file_body::FileBody;

/// Where a build's files are served from, which says what is never served.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Served {
    /// Its output directory: every file in it.
    Output,
    /// Its checkout (no output directory): never `.git`, `.env` and the rest of what Vercel never uploads, nor the
    /// source of a function in `api/`, which Vercel runs and never serves.
    Checkout,
    /// Its checkout, beside its functions in `api/` (decision 0135): nor anything in `api/`, nor the files only the
    /// platform reads (`package.json`, the lockfiles, `middleware.js`, `README.md`).
    CheckoutWithFunctions,
}

/// The files one build serves.
#[derive(Debug, Clone)]
pub(crate) struct Site {
    pub(crate) root: BuildRoot,
    pub(crate) clean_urls: bool,
    pub(crate) served: Served,
}

impl Site {
    /// The file `url_path` names: a directory serves its `index.html`, and with clean URLs `/about` (or
    /// `/about/`, the form `trailingSlash: true` redirects to) serves `about.html`. `None` for anything
    /// missing, refused, or outside the root.
    pub(crate) fn resolve(&self, url_path: &str) -> Option<PathBuf> {
        resolve(&self.root, url_path, self.clean_urls, self.served)
    }

    /// The bytes of `found`, a file `resolve` named, read only if the file opened is this build's own.
    pub(crate) async fn read(&self, found: &Path) -> Option<Vec<u8>> {
        self.root.read(found, usize::MAX).await
    }

    /// The build's own `404.html`, sent as it is read.
    pub(crate) async fn missing_page(&self) -> Option<FileBody> {
        let root = self.root.clone();
        let opened = tokio::task::spawn_blocking(move || root.open(&root.path().join("404.html")));
        let (file, meta) = opened.await.ok()??;
        Some(FileBody::new(file, meta.len()))
    }
}

pub fn resolve(root: &BuildRoot, url_path: &str, clean_urls: bool, served: Served) -> Option<PathBuf> {
    let names = CanonicalPath::of(url_path).names()?;
    // The canonical path steps nowhere: a name is a name, and this holds it to that whatever it is asked.
    if names
        .iter()
        .any(|name| name == "." || name == ".." || (served != Served::Output && never_served(name)))
    {
        return None;
    }
    let path = names.iter().fold(root.path().to_path_buf(), |path, name| path.join(name));
    let named = names.join("/");
    let refused = match served {
        Served::Output => false,
        Served::Checkout => ApiRuntime::of(&named).is_some(),
        Served::CheckoutWithFunctions => platform_file(&named),
    };
    if refused {
        return None;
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
    found.filter(|found| root.holds(found))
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

    fn site() -> (TempDir, BuildRoot) {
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
        let root = BuildRoot::new(dir.path(), "").unwrap();
        (dir, root)
    }

    #[test]
    fn serves_files_directories_and_clean_urls() {
        let (_dir, root) = site();
        let (root, at) = (&root, root.path());
        assert_eq!(resolve(root, "/", false, Served::Output), Some(at.join("index.html")));
        assert_eq!(resolve(root, "/docs/", false, Served::Output), Some(at.join("docs/index.html")));
        assert_eq!(resolve(root, "/about", true, Served::Output), Some(at.join("about.html")));
        assert_eq!(resolve(root, "/about/", true, Served::Output), Some(at.join("about.html")));
        assert_eq!(resolve(root, "/about", false, Served::Output), None);
        assert_eq!(resolve(root, "/v1.2", true, Served::Output), Some(at.join("v1.2.html")));
        assert_eq!(resolve(root, "/a%20b.txt", false, Served::Output), Some(at.join("a b.txt")));
    }

    #[test]
    fn never_leaves_the_served_directory() {
        let (_dir, root) = site();
        for path in [
            "/../secret",
            "/docs/../../secret",
            "/%2e%2e/secret",
            "/docs%2f..%2f..%2fsecret",
            "/%zz",
            "/%+2e%-1",
            "/a%2",
            "/a\\b",
        ] {
            assert_eq!(resolve(&root, path, true, Served::Output), None, "{path}");
        }
    }

    #[test]
    fn finds_a_file_by_every_spelling_the_routes_read_as_its_path() {
        let (_dir, root) = site();
        for path in
            ["/docs/index.html", "/%64ocs/index%2Ehtml", "//docs//index.html", "/x/../docs/./index.html"]
        {
            assert_eq!(
                resolve(&root, path, false, Served::Output),
                Some(root.path().join("docs/index.html")),
                "{path}"
            );
        }
    }

    #[test]
    fn never_serves_a_function_s_source_nor_what_only_the_platform_reads_from_a_checkout() {
        let (dir, root) = site();
        for path in
            ["api/hello.js", "api/users/[id].ts", "api/index.html", ".weft/function-host.mjs", "package.json"]
        {
            let file = dir.path().join(path);
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            std::fs::write(file, "source").unwrap();
        }
        let found = |path: &str, served| resolve(&root, path, true, served).is_some();
        for path in
            ["/api/hello.js", "/api/hello%2ejs", "/api//users/%5Bid%5D.ts", "/.weft/function-host.mjs"]
        {
            assert!(
                !found(path, Served::Checkout),
                "{path}: a function's source, even from a deploy made before"
            );
            assert!(!found(path, Served::CheckoutWithFunctions), "{path}");
        }
        for path in ["/api", "/api/", "/api/index.html", "/package.json"] {
            assert!(!found(path, Served::CheckoutWithFunctions), "{path}: only the platform reads it");
        }
        assert!(
            found("/package.json", Served::Checkout),
            "a site with no functions serves every file it holds"
        );
        assert!(found("/api/index.html", Served::Checkout));
        assert!(found("/", Served::CheckoutWithFunctions) && found("/about", Served::CheckoutWithFunctions));
        assert!(found("/api/hello.js", Served::Output), "an output directory serves every file it holds");
    }

    #[test]
    fn refuses_a_file_swapped_for_a_link_out_after_it_was_resolved() {
        let (_dir, root) = site();
        let secret = TempDir::new("router-files-secret");
        std::fs::write(secret.path().join("agent.env"), "WEFT_AGENT_TOKEN=x").unwrap();
        let found = resolve(&root, "/about", true, Served::Output).unwrap();
        assert!(root.open(&found).is_some());
        std::fs::remove_file(&found).unwrap();
        std::os::unix::fs::symlink(secret.path().join("agent.env"), &found).unwrap();
        assert!(root.open(&found).is_none(), "an app swapped a link in after resolve looked");
    }

    #[test]
    fn names_common_content_types() {
        assert_eq!(content_type(Path::new("app.JS")), "text/javascript; charset=utf-8");
        assert_eq!(content_type(Path::new("x.unknown")), "application/octet-stream");
    }
}
