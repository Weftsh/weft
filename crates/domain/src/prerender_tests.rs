use super::*;

fn config() -> Prerender {
    Prerender { expiration: Some(600), ..Prerender::default() }
}

#[test]
fn keeps_an_answer_by_the_whole_query_sorted_when_no_parameters_are_listed() {
    let prerender = config();
    assert_eq!(prerender.query_key(Some("b=2&a=1")), "a=1&b=2");
    assert_eq!(prerender.query_key(Some("a=1&b=2")), prerender.query_key(Some("b=2&a=1")));
    assert_eq!(prerender.query_key(None), "");
    assert_eq!(prerender.query_key(Some("&&")), "");
    assert_eq!(
        prerender.query_key(Some("tag=b&page=1&tag=a")),
        "page=1&tag=b&tag=a",
        "one name's, as they came"
    );
}

#[test]
fn keeps_an_answer_by_the_listed_parameters_alone() {
    let listed = Prerender { allow_query: Some(vec!["page".to_owned()]), ..config() };
    assert_eq!(listed.query_key(Some("utm=x&page=2")), "page=2");
    assert_eq!(listed.query_key(Some("utm=y&page=2")), listed.query_key(Some("page=2")));
    let none = Prerender { allow_query: Some(Vec::new()), ..config() };
    assert_eq!(none.query_key(Some("page=2&utm=x")), "");
}

#[test]
fn gives_the_function_no_query_unless_the_config_passes_it() {
    let kept = Prerender { allow_query: Some(vec!["__pathname".to_owned()]), ..config() };
    assert_eq!(kept.query_passed("__pathname=/blog"), None);
    let passed = Prerender { pass_query: true, ..kept };
    let asked = |query| passed.query_key(Some(query));
    assert_eq!(passed.query_passed(&asked("utm=x&__pathname=/blog")), Some("__pathname=/blog"));
    assert_eq!(passed.query_passed(&asked("utm=x")), None);
    let whole = Prerender { pass_query: true, ..config() };
    assert_eq!(
        whole.query_passed(&whole.query_key(Some("b=2&a=1"))),
        Some("a=1&b=2"),
        "the query it is kept by"
    );
}

#[test]
fn gives_the_function_only_the_listed_headers_and_host_and_never_accept_encoding() {
    let all = config();
    assert!(all.header_passed("Cookie"));
    assert!(!all.header_passed("Accept-Encoding"));
    let listed = Prerender { allow_header: Some(vec!["x-next-revalidated-tags".to_owned()]), ..config() };
    assert!(listed.header_passed("X-Next-Revalidated-Tags"));
    assert!(listed.header_passed("host"));
    assert!(!listed.header_passed("cookie"));
    assert!(!listed.header_passed("accept-encoding"));
}

#[test]
fn an_answer_is_fresh_until_it_expires_then_stale_then_gone() {
    let prerender = Prerender { stale_expiration: Some(3600), ..config() };
    assert_eq!(prerender.freshness(0, false), Freshness::Fresh);
    assert_eq!(prerender.freshness(599, false), Freshness::Fresh);
    assert_eq!(prerender.freshness(600, false), Freshness::Stale);
    assert_eq!(prerender.freshness(3599, false), Freshness::Stale);
    assert_eq!(prerender.freshness(3600, false), Freshness::Gone);
}

#[test]
fn an_answer_that_never_expires_is_stale_only_once_its_group_marks_it() {
    let forever = Prerender { expiration: None, ..config() };
    assert_eq!(forever.freshness(u64::MAX, false), Freshness::Fresh);
    assert_eq!(forever.freshness(0, true), Freshness::Stale);
    assert_eq!(config().freshness(10, true), Freshness::Stale);
}

#[test]
fn keeps_pages_redirects_and_missing_pages_and_nothing_else() {
    for status in [200, 301, 302, 303, 307, 308, 404, 410] {
        assert!(kept_status(status), "{status}");
    }
    for status in [201, 204, 206, 304, 400, 401, 403, 429, 500, 502, 503] {
        assert!(!kept_status(status), "{status}");
    }
}

#[test]
fn never_keeps_a_cookie_or_what_one_connection_carries() {
    assert!(!kept_header("Set-Cookie"));
    assert!(!kept_header("transfer-encoding"));
    assert!(!kept_header("Content-Length"));
    assert!(kept_header("content-type"));
    assert!(kept_header("cache-control"));
}

#[test]
fn never_shows_the_bypass_digest_in_debug_output() {
    let prerender = Prerender { bypass_digest: Some("ab".repeat(32)), ..config() };
    let shown = format!("{prerender:?}");
    assert!(!shown.contains("abab"), "{shown}");
    assert!(shown.contains("bypass: true"), "{shown}");
}

#[test]
fn the_compiled_routes_carry_each_functions_config_and_find_its_group() {
    let page = Prerender { group: Some(1), ..config() };
    let other = Prerender { group: Some(2), ..config() };
    let output = crate::BuildOutput {
        functions: vec![
            "dsg/index.html".to_owned(),
            "page-data/dsg/page-data.json".to_owned(),
            "api/hi".to_owned(),
        ],
        prerenders: [
            ("dsg/index.html".to_owned(), page.clone()),
            ("page-data/dsg/page-data.json".to_owned(), page.clone()),
            ("other/index.html".to_owned(), other),
        ]
        .into(),
        ..crate::BuildOutput::default()
    };
    let (routes, _) = output.compile();
    assert_eq!(routes.prerender("dsg/index.html"), Some(&page));
    assert_eq!(routes.prerender("api/hi"), None);
    let grouped: Vec<&str> = routes.grouped_with("dsg/index.html", 1).collect();
    assert_eq!(grouped, ["page-data/dsg/page-data.json"]);
}

#[test]
fn a_deploy_written_before_prerenders_were_kept_still_reads() {
    let old = r#"{"routes": [], "functions": ["fn"]}"#;
    let output: crate::BuildOutput = serde_json::from_str(old).unwrap();
    assert!(output.prerenders.is_empty());
}
