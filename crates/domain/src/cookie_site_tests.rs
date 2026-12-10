use super::*;

#[test]
fn names_weft_cookies_for_their_host_alone_over_https_and_plainly_over_http() {
    assert_eq!(own_cookie("weft_preview", true), "__Host-weft_preview");
    assert_eq!(own_cookie("weft_session", false), "weft_session");
}

#[test]
fn counts_sites_by_the_public_suffix_list() {
    for (host, expected) in [
        ("preview.example.com", "example.com"),
        ("main--shop.preview.example.com", "example.com"),
        ("Example.COM.", "example.com"),
        ("shop.example.co.uk", "example.co.uk"),
        // A suffix on the list's private part: each name under it is a site of its own.
        ("shop.github.io", "shop.github.io"),
        ("app.weft.localhost", "weft.localhost"),
        ("203.0.113.7", "203.0.113.7"),
        ("[2001:db8::1]", "[2001:db8::1]"),
    ] {
        assert_eq!(site(host), expected, "{host}");
    }
}

#[test]
fn knows_a_domain_on_the_public_suffix_list_from_one_that_is_not() {
    assert!(public_suffix("github.io"));
    assert!(public_suffix("co.uk"));
    assert!(public_suffix("vercel.app"));
    assert!(!public_suffix("example.com"));
    assert!(!public_suffix("preview.example.com"));
    // A top-level domain the list lacks is a suffix only by the default rule, which no one registered.
    assert!(!public_suffix("localhost"));
    assert!(!public_suffix("preview.weft.localhost"));
}

#[test]
fn previews_under_the_apps_domain_share_its_site() {
    let at = PreviewSite::of("preview.example.com", &["example.com", "weft.example.com"]);
    assert_eq!(at, PreviewSite::SharedWith("example.com".to_owned()));
    let line = at.line("preview.example.com");
    assert!(line.contains("share a site with example.com"), "{line}");
    assert!(line.contains("WEFT_PREVIEWS_DOMAIN"), "{line}");
}

#[test]
fn previews_on_the_control_planes_site_share_it_too() {
    let at = PreviewSite::of("previews.example.dev", &["apps.example.net", "cp.example.dev"]);
    assert_eq!(at, PreviewSite::SharedWith("cp.example.dev".to_owned()));
}

#[test]
fn previews_on_a_domain_of_their_own_say_the_list_would_keep_them_apart() {
    let at = PreviewSite::of("example-previews.com", &["example.com", "weft.example.com"]);
    assert_eq!(at, PreviewSite::OwnDomain);
    assert!(at.line("example-previews.com").contains("Public Suffix List"));
}

#[test]
fn previews_on_a_public_suffix_keep_each_ones_cookies_to_it() {
    let at = PreviewSite::of("github.io", &["github.com"]);
    assert_eq!(at, PreviewSite::Kept);
    assert!(at.line("github.io").contains("stay its own"));
}

#[test]
fn self_hosts_default_domain_is_one_site_with_everyone_on_sslip() {
    assert_eq!(site("preview.203-0-113-7.sslip.io"), site("203-0-113-7.sslip.io"));
    assert_eq!(site("203-0-113-7.sslip.io"), "sslip.io");
}
