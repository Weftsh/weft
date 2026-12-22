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

/// `parts` in turn, each the deploy's (`Ok`) or the request's (`Err`).
fn joined(parts: &[Result<&str, &str>]) -> Filled {
    let mut filled = Filled::default();
    for part in parts {
        match part {
            Ok(own) => filled.push_own(own),
            Err(asked) => filled.push_asked(asked),
        }
    }
    filled
}

/// What a deploy writes goes where it says, for a rewrite and a redirect alike.
#[test]
fn a_visitors_part_names_a_page_or_a_name_under_the_host_the_deploy_wrote() {
    for (parts, url) in [
        (&[Ok("https://api.example.com"), Err("/v1/users")][..], "https://api.example.com/v1/users"),
        (&[Ok("https://api.example.com"), Err("?page=2")], "https://api.example.com?page=2"),
        (&[Ok("https://api.example.com"), Err("/data"), Ok(".json")], "https://api.example.com/data.json"),
        (&[Ok("https://api.example.com:8443"), Err("/a"), Err("b")], "https://api.example.com:8443/ab"),
        (&[Ok("https://"), Err("a.b"), Ok(".example.com/")], "https://a.b.example.com/"),
        (
            &[Ok("https://"), Err("qa"), Ok("-shop.example.com/"), Err("x@y")],
            "https://qa-shop.example.com/x@y",
        ),
        (&[Ok("https://v2.api"), Err("-eu"), Ok(".example.com/")], "https://v2.api-eu.example.com/"),
        (&[Ok("https://api-"), Err("2"), Ok(".example.com"), Err("/a")], "https://api-2.example.com/a"),
        (&[Ok("https://example.com/"), Err("//a.example"), Ok("/b")], "https://example.com///a.example/b"),
    ] {
        assert_eq!(joined(parts).into_destination(), url, "a rewrite");
        assert_eq!(joined(parts).into_location(), url, "a redirect");
    }
}

/// What would make another host of the one the deploy wrote is a path there, or on the app's own site.
#[test]
fn a_visitors_part_never_makes_another_host_of_the_one_the_deploy_wrote() {
    for (parts, url) in [
        (
            &[Ok("https://api.example.com"), Err(".evil.example/x")][..],
            "https://api.example.com/.evil.example/x",
        ),
        (&[Ok("https://api.example.com"), Err("@evil.example")], "https://api.example.com/@evil.example"),
        (&[Ok("https://cdn.example.com"), Err(".evil"), Ok(".zip")], "https://cdn.example.com/.evil.zip"),
        (&[Ok("https://api.example.com"), Err(":81"), Ok("/x")], "https://api.example.com/:81/x"),
        (&[Ok("https://"), Err("evil.example/"), Ok(".example.com/")], "/https://evil.example/.example.com/"),
        (
            &[Ok("https://"), Err("evil.example\\"), Ok(".example.com/")],
            "/https://evil.example\\.example.com/",
        ),
        (
            &[Ok("https://"), Err("a@evil.example:80"), Ok(".example.com")],
            "/https://a@evil.example:80.example.com",
        ),
        (&[Ok("https://api"), Err("/x"), Ok(".example.com/")], "/https://api/x.example.com/"),
    ] {
        assert_eq!(joined(parts).into_destination(), url, "a rewrite");
        assert_eq!(joined(parts).into_location(), url, "a redirect");
    }
}

/// The deploy leaves the host for the request to finish: the usual redirect to `www.`, from its `has` on the host. A
/// redirect is followed by the visitor's own browser, which shows where it leads; a rewrite is asked by the server, and
/// a site the visitor names is not one the deploy does.
#[test]
fn a_host_the_deploy_leaves_open_is_the_requests_to_finish_for_a_redirect_alone() {
    for (parts, url) in [
        (&[Ok("https://www."), Err("shop.example"), Ok("/"), Err("a")][..], "https://www.shop.example/a"),
        (&[Ok("https://"), Err("shop.example"), Ok("/a")], "https://shop.example/a"),
        (&[Ok("https://"), Err("shop.example"), Ok(":8443/a")], "https://shop.example:8443/a"),
        (&[Ok("https://"), Err("eu"), Ok("."), Err("shop.example")], "https://eu.shop.example"),
        (&[Ok("https://shop"), Err(".example"), Ok("/a")], "https://shop.example/a"),
        (&[Ok("https://shop.example:"), Err("8443"), Ok("/a")], "https://shop.example:8443/a"),
    ] {
        assert_eq!(joined(parts).into_location(), url);
        assert_eq!(joined(parts).into_destination(), format!("/{url}"));
    }
}
