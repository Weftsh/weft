//! The router's own readers of what a visitor sends: the PROXY header an edge server writes before a connection, a
//! URL path to the file it names, and a query's parameters.

use std::net::{IpAddr, SocketAddr};
use std::path::{Component, Path, PathBuf};
use std::sync::OnceLock;

use axum::http::Uri;
use weft_domain::{ApiRuntime, CanonicalPath, LocalPath, never_served, platform_file};
use weft_router::parsers::{
    BuildRoot, Served, file_for, image_parameter, preview_query, proxy_extension, proxy_said,
    read_proxy_header, write_proxy_header,
};

/// Whatever the bytes, the header is read or refused, never past the bytes it was given, and what it says and the
/// extension an edge server signs it with are found within it or not at all; and a header the router writes is read
/// back as the visitor it names, whatever follows it, and as "more to come" while it is cut short.
pub fn proxy_header(data: &[u8]) {
    if let Ok(Some((taken, _))) = read_proxy_header(data) {
        assert!((16..=data.len()).contains(&taken), "took {taken} of {}", data.len());
        let header = &data[..taken];
        if let Some(value) = proxy_extension(header, 0xE0) {
            assert!(value.len() + 3 <= taken - 16, "an extension of {} in {taken}", value.len());
        }
        assert!(proxy_said(header).is_none_or(|said| said.len() <= taken - 14));
    }
    let Some((visitor, local)) = addresses(data) else { return };
    let header = write_proxy_header(visitor, local);
    let mut sent = header.clone();
    sent.extend_from_slice(data);
    let named = SocketAddr::new(visitor.ip().to_canonical(), visitor.port());
    assert_eq!(read_proxy_header(&sent), Ok(Some((header.len(), Some(named)))));
    for cut in 0..header.len() {
        assert_eq!(read_proxy_header(&header[..cut]), Ok(None), "cut at {cut}");
    }
}

/// Two addresses made of the first bytes: IPv4 or IPv6 by the first byte's lowest bit.
fn addresses(data: &[u8]) -> Option<(SocketAddr, SocketAddr)> {
    let (&kind, rest) = data.split_first()?;
    let address = |bytes: &[u8]| -> Option<SocketAddr> {
        let (ip, port) = if kind & 1 == 0 {
            (IpAddr::from(<[u8; 4]>::try_from(bytes.get(..4)?).ok()?), bytes.get(4..6)?)
        } else {
            (IpAddr::from(<[u8; 16]>::try_from(bytes.get(..16)?).ok()?), bytes.get(16..18)?)
        };
        Some(SocketAddr::new(ip, u16::from_be_bytes([port[0], port[1]])))
    };
    let width = if kind & 1 == 0 { 6 } else { 18 };
    Some((address(rest)?, address(rest.get(width..)?)?))
}

/// A URL path names a file under the build's root or nothing: never a file outside it, never one named by `..`, and,
/// served from a checkout, never `.env`, `.git` or anything else Vercel would not upload, nor a function's source in
/// `api/`, nor, beside functions, anything in `api/` or a file only the platform reads. Read in its one spelling, a path
/// is from the root, steps nowhere, reads the same again, and names the same file.
pub fn url_path(data: &[u8]) {
    let Ok(url_path) = std::str::from_utf8(data) else { return };
    let path = CanonicalPath::of(url_path);
    assert_eq!(
        CanonicalPath::of(path.as_str()).as_str(),
        path.as_str(),
        "{url_path:?} reads as another path again"
    );
    assert!(path.as_str().starts_with('/') && !path.as_str().contains("//"), "{url_path:?} is {path:?}");
    for name in path.as_str().split('/') {
        assert!(name != "." && name != ".." && !name.contains('\\'), "{url_path:?} is {path:?}");
        assert!(strictly(name.as_bytes(), false).is_some(), "{name:?} of {url_path:?} is malformed");
    }
    let root = BuildRoot::new(site(), "").expect("the site's folder is there");
    for clean_urls in [false, true] {
        for served in [Served::Output, Served::Checkout, Served::CheckoutWithFunctions] {
            let found = file_for(&root, url_path, clean_urls, served);
            assert_eq!(found, file_for(&root, path.as_str(), clean_urls, served), "{url_path:?} is {path:?}");
            let Some(file) = found else { continue };
            let inside =
                file.strip_prefix(root.path()).unwrap_or_else(|_| panic!("{file:?} is outside {root:?}"));
            assert!(file.is_file(), "{file:?} is not a file");
            for part in inside.components() {
                let Component::Normal(name) = part else { panic!("{inside:?} steps outside the root") };
                let refused = served != Served::Output && never_served(&name.to_string_lossy());
                assert!(!refused, "{inside:?} is never served");
            }
            let inside = inside.to_string_lossy();
            let function = served != Served::Output && ApiRuntime::of(&inside).is_some();
            assert!(!function, "{inside:?} is a function's source, never served from a checkout");
            let platform = served == Served::CheckoutWithFunctions && platform_file(&inside);
            assert!(!platform, "{inside:?} is read only by the platform");
        }
    }
}

/// A build's files, one folder for every run: a page, a clean URL's page, a folder's index, and what is never served
/// from a checkout, beside a secret outside the root that no path may reach.
fn site() -> &'static Path {
    static SITE: OnceLock<PathBuf> = OnceLock::new();
    SITE.get_or_init(|| {
        let base = std::env::temp_dir().join("weft-fuzz-site");
        let root = base.join("root");
        for (path, text) in [
            ("root/index.html", "home"),
            ("root/about.html", "about"),
            ("root/docs/index.html", "docs"),
            ("root/a b.txt", "space"),
            ("root/.env", "SECRET=1"),
            ("root/.git/config", "[core]"),
            ("root/node_modules/.bin/x", "x"),
            ("root/api/hello.js", "export default () => {}"),
            ("root/api/index.html", "api"),
            ("root/package.json", "{}"),
            ("root/.weft/function-host.mjs", "host"),
            ("outside.txt", "outside"),
        ] {
            let file = base.join(path);
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            std::fs::write(file, text).unwrap();
        }
        root
    })
}

/// A query's parameter, as the preview and image routes read it: well-formed percent-encoding decodes as RFC 3986
/// says, `+` as a space; a malformed escape is refused by the image route, which must not guess at a URL to fetch.
pub fn query(data: &[u8]) {
    let Ok(query) = std::str::from_utf8(data) else { return };
    let Ok(uri) = Uri::try_from(format!("/_vercel/image?{query}")) else { return };
    let Some(query) = uri.query() else { return };
    for name in ["url", "w", "next"] {
        let raw = query.split('&').find_map(|pair| pair.strip_prefix(name)?.strip_prefix('='));
        let expected = raw.and_then(|raw| strictly(raw.as_bytes(), true));
        let utf8 = expected.clone().and_then(|bytes| String::from_utf8(bytes).ok());
        assert_eq!(image_parameter(&uri, name), utf8, "image route, {name} in {query:?}");
        if expected.is_some() {
            assert_eq!(preview_query(&uri, name), utf8, "preview route, {name} in {query:?}");
        }
        // Where a sign-in goes on to, as the query decodes to it, is never another site's as a browser reads it: tabs
        // and line breaks gone, `\` the same as `/`.
        if let Some(path) = utf8.as_deref().and_then(LocalPath::parse) {
            let read = path.as_str().replace(['\t', '\r', '\n'], "").replace('\\', "/");
            assert!(read.starts_with('/') && !read.starts_with("//"), "{name} in {query:?} leaves the site");
        }
    }
}

/// Percent-decoding as RFC 3986 says: `%` and two hexadecimal digits are that byte, any other `%` is malformed.
fn strictly(text: &[u8], plus_is_space: bool) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(text.len());
    let mut rest = text;
    while let Some((&byte, after)) = rest.split_first() {
        rest = after;
        match byte {
            b'%' => {
                let [high, low, ..] = *rest else { return None };
                out.push(u8::try_from(hex(high)? * 16 + hex(low)?).ok()?);
                rest = &rest[2..];
            }
            b'+' if plus_is_space => out.push(b' '),
            other => out.push(other),
        }
    }
    Some(out)
}

fn hex(digit: u8) -> Option<u32> {
    char::from(digit).to_digit(16)
}
