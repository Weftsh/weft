//! A path on this same site, from words somebody else may have written: where a sign-in goes on to.
//!
//! A browser reads more than `https://` as another site. `//evil.example` is one, `/\evil.example` is the same to it,
//! and it drops every tab and line break before it reads a URL at all, so `/<tab>/evil.example` is too. So this takes
//! what a path really is, `/` and visible ASCII, and nothing else; anything a path may hold beyond that arrives
//! percent-encoded. A backslash in the query is only a backslash, and browsers send it as it is.

use std::fmt;

/// A path, with its query if it has one, that a browser cannot read as another site's.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LocalPath(String);

impl LocalPath {
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        let rest = text.strip_prefix('/')?;
        let (path, query) = rest.split_once('?').unwrap_or((rest, ""));
        let plain = path.bytes().all(|byte| byte.is_ascii_graphic() && byte != b'\\');
        let plain = plain && query.bytes().all(|byte| byte.is_ascii_graphic());
        (plain && !rest.starts_with('/')).then(|| Self(text.to_owned()))
    }

    /// The site's first page.
    #[must_use]
    pub fn root() -> Self {
        Self("/".to_owned())
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for LocalPath {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;

    #[test]
    fn takes_a_path_and_its_query_as_they_are() {
        for path in [
            "/",
            "/servers",
            "/project/?name=shop&tab=env",
            "/v1/auth/preview?host=a.b&path=%2Fdocs%20x&origin=https%3A%2F%2Fa.b",
            "/%09/still-encoded",
            "/a//b",
            "/search?q=a\\b",
        ] {
            assert_eq!(LocalPath::parse(path).map(|p| p.to_string()).as_deref(), Some(path));
        }
    }

    #[test]
    fn refuses_whatever_a_browser_would_read_as_another_site() {
        for elsewhere in [
            "https://evil.example/",
            "//evil.example",
            "/\\evil.example",
            "/\t/evil.example",
            "/\n/evil.example",
            "/\r\n/evil.example",
            "\\/evil.example",
            "/a\\b?q=1",
            "/?q=a\tb",
            " /servers",
            "/ser vers",
            "/caf\u{e9}",
            "evil.example",
            "",
        ] {
            assert_eq!(LocalPath::parse(elsewhere), None, "{elsewhere:?}");
        }
    }

    proptest! {
        /// As a browser reads it (WHATWG's URL standard): tabs and line breaks gone, `\` the same as `/`.
        #[test]
        fn is_never_another_sites_to_a_browser(text in "[/\\\\\t\r\n a-z:.%?]{0,12}") {
            if let Some(path) = LocalPath::parse(&text) {
                let read: String =
                    path.as_str().chars().filter(|c| !matches!(c, '\t' | '\r' | '\n')).collect();
                let read = read.replace('\\', "/");
                prop_assert!(read.starts_with('/') && !read.starts_with("//"), "{read:?}");
            }
        }
    }
}
