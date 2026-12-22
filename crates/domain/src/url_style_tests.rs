use proptest::prelude::*;

use super::*;

fn style(clean_urls: bool, trailing_slash: Option<bool>) -> UrlStyle {
    UrlStyle { clean_urls, trailing_slash }
}

fn canonical(path: &str, clean_urls: bool, trailing_slash: Option<bool>) -> Option<String> {
    canonical_path(&CanonicalPath::of(path), &style(clean_urls, trailing_slash))
}

#[test]
fn leaves_every_path_alone_by_default() {
    for path in ["/", "/about", "/about/", "/about.html", "/index.html", "/logo.png/"] {
        assert_eq!(canonical(path, false, None), None, "{path}");
    }
}

#[test]
fn drops_html_and_index_with_clean_urls() {
    let cases = [
        ("/about.html", Some("/about")),
        ("/about.html/", Some("/about")),
        ("/docs/intro.html", Some("/docs/intro")),
        ("/index.html", Some("/")),
        ("/index", Some("/")),
        ("/index/", Some("/")),
        ("/blog/index", Some("/blog")),
        ("/blog/index.html", Some("/blog")),
        ("/about", None),
        ("/", None),
        ("/reindex", None),
        ("/blog/reindex.json", None),
    ];
    for (path, expected) in cases {
        assert_eq!(canonical(path, true, None).as_deref(), expected, "{path}");
    }
}

#[test]
fn keeps_the_slash_on_clean_urls_when_trailing_slash_is_on() {
    assert_eq!(canonical("/about.html", true, Some(true)).as_deref(), Some("/about/"));
    assert_eq!(canonical("/blog/index", true, Some(true)).as_deref(), Some("/blog/"));
    assert_eq!(canonical("/index.html", true, Some(true)).as_deref(), Some("/"));
}

#[test]
fn adds_a_slash_to_pages_and_removes_it_from_files() {
    let cases = [
        ("/docs", Some("/docs/")),
        ("/docs/intro", Some("/docs/intro/")),
        ("/docs/", None),
        ("/logo.png", None),
        ("/logo.png/", Some("/logo.png")),
        ("/assets/app.min.js/", Some("/assets/app.min.js")),
        ("/v1.2-beta/", None),
        ("/.well-known/security.txt", None),
        ("/.well-known", None),
        ("/", None),
        ("/a//b", Some("/a/b/")),
    ];
    for (path, expected) in cases {
        assert_eq!(canonical(path, false, Some(true)).as_deref(), expected, "{path}");
    }
}

#[test]
fn removes_a_trailing_slash_but_never_from_the_root() {
    assert_eq!(canonical("/docs/", false, Some(false)).as_deref(), Some("/docs"));
    assert_eq!(canonical("/docs/intro/", false, Some(false)).as_deref(), Some("/docs/intro"));
    assert_eq!(canonical("/docs", false, Some(false)), None);
    assert_eq!(canonical("/", false, Some(false)), None);
}

proptest! {
    /// A redirect that leads to another redirect is a loop or a wasted round trip: for ordinary paths (one
    /// dot at most in a segment) the canonical form of a path is canonical. Vercel's own rules take two hops
    /// for oddities such as `/a.html/index`, and so do these.
    #[test]
    fn redirects_once_and_never_in_a_loop(
        segments in proptest::collection::vec("[a-z]{1,4}(\\.[a-z]{1,4})?", 0..4),
        trailing in any::<bool>(),
        clean_urls in any::<bool>(),
        trailing_slash in proptest::option::of(any::<bool>()),
    ) {
        let mut path = format!("/{}", segments.join("/"));
        if trailing && path != "/" {
            path.push('/');
        }
        let style = style(clean_urls, trailing_slash);
        if let Some(location) = canonical_path(&CanonicalPath::of(&path), &style) {
            prop_assert_ne!(&location, &path);
            prop_assert_eq!(canonical_path(&CanonicalPath::of(&location), &style), None, "{} -> {}", path, location);
        }
    }
}
