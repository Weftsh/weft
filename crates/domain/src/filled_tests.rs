use super::*;

/// `own` as the deploy wrote it, then `asked` from the request, then `rest` of the deploy's.
fn filled(own: &str, asked: &str, rest: &str) -> Filled {
    let mut filled = Filled::default();
    filled.push_own(own);
    filled.push_asked(asked);
    filled.push_own(rest);
    filled
}

#[test]
fn a_redirect_keeps_to_the_site_the_deploy_names() {
    for (own, asked, rest, location) in [
        // What a deploy writes, as it was.
        ("/new/", "intro", "", "/new/intro"),
        ("/", "", "", "/"),
        ("docs/", "intro", "", "docs/intro"),
        ("https://", "shop", ".example.com/", "https://shop.example.com/"),
        ("//cdn.example.com/", "a", "", "//cdn.example.com/a"),
        ("myapp://open/", "7", "", "myapp://open/7"),
        ("mailto:help@example.com", "", "", "mailto:help@example.com"),
        ("?page=", "a:b", "", "?page=a:b"),
        ("", "a/b:c", "", "a/b:c"),
        ("", ":", "", ":"),
        // What a visitor would make of it.
        ("/", "/evil.example", "", "/evil.example"),
        ("/", "", "/evil.example", "/evil.example"),
        ("/", "\\evil.example", "", "/evil.example"),
        ("/", "\t/evil.example", "", "/evil.example"),
        ("", "//evil.example/a", "", "/evil.example/a"),
        ("", "https://evil.example", "/x", "/https://evil.example/x"),
        ("", "javascript:alert(1)", "", "/javascript:alert(1)"),
        ("", "java\tscript:alert(1)", "", "/java\tscript:alert(1)"),
    ] {
        assert_eq!(filled(own, asked, rest).into_location(), location, "{own}[{asked}]{rest}");
    }
}

#[test]
fn a_rewrite_is_a_path_from_the_root_or_the_url_the_deploy_names() {
    for (own, asked, rest, destination) in [
        ("/docs/", "intro", "", "/docs/intro"),
        ("docs/", "intro", "", "/docs/intro"),
        ("https://api.example.com/", "v1", "", "https://api.example.com/v1"),
        ("HTTP://api.example.com", "", "", "HTTP://api.example.com"),
        ("@", "192.0.2.7/latest", "", "/@192.0.2.7/latest"),
        ("", "@192.0.2.7/latest", "", "/@192.0.2.7/latest"),
        ("", "http://192.0.2.7/latest", "", "/http://192.0.2.7/latest"),
        ("ht", "tp://192.0.2.7/", "", "/http://192.0.2.7/"),
        ("ftp://files.example.com/", "a", "", "/ftp://files.example.com/a"),
    ] {
        assert_eq!(filled(own, asked, rest).into_destination(), destination, "{own}[{asked}]{rest}");
    }
}
