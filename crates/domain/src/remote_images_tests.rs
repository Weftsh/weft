use super::*;

fn url(text: &str) -> RemoteUrl {
    RemoteUrl::parse(text).unwrap_or_else(|| panic!("{text} should parse"))
}

fn pattern(hostname: &str, pathname: Option<&str>) -> RemotePattern {
    RemotePattern {
        protocol: Some("https".to_owned()),
        hostname: hostname.to_owned(),
        pathname: pathname.map(str::to_owned),
        ..RemotePattern::default()
    }
}

#[test]
fn reads_only_plain_http_and_https_urls() {
    let parsed = url("HTTPS://Cdn.Example.com:8443/a/b.png?v=1#top");
    assert_eq!(
        (parsed.scheme.as_str(), parsed.host.as_str(), parsed.port),
        ("https", "cdn.example.com", Some(8443))
    );
    assert_eq!((parsed.path.as_str(), parsed.query.as_deref()), ("/a/b.png", Some("v=1")));
    assert_eq!(parsed.to_url(), "https://cdn.example.com:8443/a/b.png?v=1");
    assert_eq!(url("https://cdn.example.com").path, "/");
    for refused in [
        "ftp://cdn.example.com/a.png",
        "https://user:secret@cdn.example.com/a.png",
        "https://[::1]/a.png",
        "https://cdn.example.com:99999/a.png",
        "https:///a.png",
        "https://cdn..example.com/a.png",
        "/a.png",
    ] {
        assert_eq!(RemoteUrl::parse(refused), None, "{refused}");
    }
}

#[test]
fn matches_hostnames_as_next_js_does() {
    let one = pattern("*.example.com", None);
    assert!(one.matches(&url("https://cdn.example.com/a.png")));
    assert!(!one.matches(&url("https://a.cdn.example.com/a.png")), "* is one label");
    assert!(!one.matches(&url("https://example.com/a.png")));
    let any = pattern("**.example.com", None);
    assert!(any.matches(&url("https://a.cdn.example.com/a.png")));
    assert!(!any.matches(&url("https://example.com/a.png")), "** is one label or more");
    assert!(!any.matches(&url("https://example.com.evil.net/a.png")));
    assert!(!pattern("example.com", None).matches(&url("https://evil-example.com/a.png")));
}

#[test]
fn matches_the_protocol_port_path_and_query_it_names() {
    let images = pattern("cdn.example.com", Some("/account123/**"));
    assert!(images.matches(&url("https://cdn.example.com/account123/a/b.png")));
    assert!(!images.matches(&url("https://cdn.example.com/account124/a.png")));
    assert!(!images.matches(&url("http://cdn.example.com/account123/a.png")), "https only");
    assert!(!images.matches(&url("https://cdn.example.com:8443/account123/a.png")), "no port named: none");
    let flat = pattern("cdn.example.com", Some("/img/*.png"));
    assert!(flat.matches(&url("https://cdn.example.com/img/a.png")));
    assert!(!flat.matches(&url("https://cdn.example.com/img/sub/a.png")), "* stays in one segment");
    let ported = RemotePattern { port: Some("8443".to_owned()), ..pattern("cdn.example.com", None) };
    assert!(ported.matches(&url("https://cdn.example.com:8443/a.png")));
    let versioned = RemotePattern { search: Some("?v=1".to_owned()), ..pattern("cdn.example.com", None) };
    assert!(versioned.matches(&url("https://cdn.example.com/a.png?v=1")));
    assert!(!versioned.matches(&url("https://cdn.example.com/a.png?v=2")));
    let domain = RemotePattern::domain("Img.Example.com");
    assert!(domain.matches(&url("http://img.example.com/x/y.jpg")));
}
