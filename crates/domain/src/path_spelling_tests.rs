//! A path is one path however a visitor writes it: `/admin`, `/%61dmin`, `//admin` and `/x/../admin` meet the same
//! rules and find the same files and functions, so no rule is stepped around by a spelling. And no redirect a deploy
//! writes within its own site leads off it, whatever the path or the query a visitor sends.

use std::sync::LazyLock;

use proptest::prelude::*;

use crate::deploy_spec::{Conditions, HeaderRule, Redirect, Rewrite, RouteCondition, UrlStyle};
use crate::{
    BuildOutput, ConfigKind, DeploySpec, FileOverride, OutputOutcome, OutputResolution, OutputRoute,
    OutputRoutes, Resolution, RouteEntry, RouteOutcome, RouteRequest, RouteTable, transforms::decoded,
};

/// One name of a path, and how a visitor writes it: what each byte is written as, and what goes before the name.
type Written = (Vec<u8>, usize);

/// `path` as `written` spells it: each byte as it is, or percent-encoded in lower or upper case; and each slash as it
/// is, twice, or with a folder stepped into and out of again.
fn respelled(path: &str, written: &Written) -> String {
    let (ways, before) = written;
    let mut out = String::new();
    for (at, byte) in path.bytes().enumerate() {
        let way = ways.get(at % ways.len().max(1)).copied().unwrap_or_default();
        match (byte, way % 4) {
            (b'/', 0) if at == *before => out.push_str("//"),
            (b'/', 1) if at == *before => out.push_str("/./"),
            (b'/', 2) if at == *before => out.push_str("/x/%2E./"),
            (b'/', 3) if at == *before => out.push_str("/\\"),
            (b'/', _) => out.push('/'),
            (_, 1) => out.push_str(&format!("%{byte:02x}")),
            (_, 2) | (b' ' | b'%' | b'?' | b'#' | 128.., _) => out.push_str(&format!("%{byte:02X}")),
            _ => out.push(char::from(byte)),
        }
    }
    out
}

fn written() -> impl Strategy<Value = Written> {
    (proptest::collection::vec(0u8..4, 1..12), 0usize..24)
}

/// The files of a build, found as the router finds them: by decoded names.
fn is_a_file(path: &str) -> bool {
    let names: Vec<String> = path.split('/').filter(|name| !name.is_empty()).map(decoded).collect();
    if names.iter().any(|name| name == "." || name == ".." || name.contains('/')) {
        return false;
    }
    ["admin/index.html", "admin/a b.txt", "café.html", "about.html", "docs/x(1).html"]
        .contains(&names.join("/").as_str())
}

const PATHS: [&str; 16] = [
    "/admin",
    "/admin/",
    "/admin/a b.txt",
    "/admin/index.html",
    "/café.html",
    "/café",
    "/about",
    "/about.html",
    "/docs/x(1).html",
    "/docs/x(1)",
    "/api/hello",
    "/api/hello/",
    "/api/a&b",
    "/shop/[id]",
    "/100%",
    "/",
];

static TABLE: LazyLock<RouteTable> = LazyLock::new(|| {
    let mut spec = DeploySpec::empty(ConfigKind::Vercel);
    let when = Conditions::default;
    spec.redirects = vec![Redirect {
        source: "/admin/:path*".into(),
        destination: "/login".into(),
        status: 307,
        when: when(),
        env: Vec::new(),
    }];
    spec.headers = vec![HeaderRule {
        source: "/docs/(.*)".into(),
        headers: vec![("x-frame-options".into(), "DENY".into())],
        when: when(),
    }];
    let rewrite = |source: &str, destination: &str| Rewrite {
        source: source.into(),
        destination: destination.into(),
        when: when(),
        env: Vec::new(),
    };
    spec.rewrites = vec![rewrite("/shop/\\[id\\]", "/shop.html"), rewrite("/caf%c3%a9", "/menu.html")];
    RouteTable::compile(&spec).unwrap()
});

fn asked(path: &str) -> Resolution {
    let request = RouteRequest { path, host: "shop.weft.test", headers: &[], cookies: &[], query: &[] };
    TABLE.resolve(&request, is_a_file)
}

static OUTPUT: LazyLock<OutputRoutes> = LazyLock::new(|| {
    let route = |src: &str, status: Option<u16>, dest: Option<&str>| {
        OutputRoute::Route(RouteEntry {
            src: src.into(),
            status,
            dest: dest.map(Into::into),
            ..RouteEntry::default()
        })
    };
    let output = BuildOutput {
        routes: vec![
            route("^/admin(?:/.*)?$", Some(403), None),
            OutputRoute::Phase("filesystem".into()),
            route("^/shop/%5Bid%5D$", None, Some("/api/hello")),
        ],
        functions: ["admin", "api/hello", "café", "api/a&b"].map(Into::into).into(),
        overrides: vec![FileOverride {
            file: "about.html".into(),
            path: Some("about".into()),
            content_type: None,
        }],
        ..BuildOutput::default()
    };
    let (compiled, skipped) = output.compile();
    assert!(skipped.is_empty(), "{skipped:?}");
    compiled
});

fn output(path: &str) -> OutputResolution {
    OUTPUT.resolve("GET", path, is_a_file)
}

#[test]
fn a_rule_that_guards_a_path_guards_every_spelling_of_it() {
    for path in [
        "/admin/a%20b.txt",
        "/%61dmin/a%20b.txt",
        "/%61%64%6D%69%6e/a%20b.txt",
        "//admin/a%20b.txt",
        "/admin//a%20b.txt",
        "/./admin/a%20b.txt",
        "/docs/../admin/a%20b.txt",
        "/docs/%2e%2E/admin/a%20b.txt",
        "/admin\\a%20b.txt",
    ] {
        let redirected = RouteOutcome::Redirect { location: "/login".into(), status: 307 };
        assert_eq!(asked(path).outcome, redirected, "{path}");
        assert_eq!(output(path).outcome, OutputOutcome::Status(403), "{path}");
    }
}

#[test]
fn a_slash_or_a_percent_sign_inside_a_name_stays_part_of_the_name() {
    assert_eq!(asked("/admin%2Fa%20b.txt").outcome, RouteOutcome::Serve);
    assert!(!is_a_file("/admin%2Fa%20b.txt"), "one name with a slash in it, which no file has");
    assert_eq!(output("/%2561dmin").outcome, OutputOutcome::NotFound, "decoded once, never twice");
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(128))]

    #[test]
    fn every_spelling_of_a_path_gets_the_same_answer(at in 0..PATHS.len(), written in written()) {
        let plain = respelled(PATHS[at], &(vec![0], usize::MAX));
        let path = respelled(PATHS[at], &written);
        let (first, second) = (asked(&plain), asked(&path));
        prop_assert_eq!(&first, &second, "vercel.json's routes for {} and {}", plain, path);
        let (first, second) = (output(&plain), output(&path));
        prop_assert_eq!(first.headers, second.headers, "a build output's routes for {} and {}", plain, path);
        match (first.outcome, second.outcome) {
            // The file is named as the visitor or an override names it: what it is on disk is what counts.
            (OutputOutcome::Static(one), OutputOutcome::Static(other)) => prop_assert_eq!(decoded(&one), decoded(&other)),
            (one, other) => prop_assert_eq!(one, other, "a build output's routes for {} and {}", plain, path),
        }
    }
}

/// Every redirect within its own site a deploy can write, by its source: `cleanUrls`' and `trailingSlash`'s too.
static REDIRECTS: LazyLock<Vec<(RouteTable, String)>> = LazyLock::new(|| {
    let next = |field: &str| RouteCondition {
        field: field.into(),
        key: Some("next".into()),
        value: None,
        tests: Vec::new(),
    };
    let mut tables = Vec::new();
    for (source, destination) in [
        ("(.*)", "$1"),
        ("/(.*)", "/$1"),
        ("/old(.*)", "$1"),
        ("/old/:path*", "/:path*"),
        ("/(.*)/", "/$1?from=x"),
        ("/:path*", "/:next"),
        ("/:path*", ":next"),
        ("/old/(.*)", ":next/$1"),
    ] {
        let mut spec = DeploySpec::empty(ConfigKind::Vercel);
        let has = if destination.contains(":next") { vec![next("query")] } else { Vec::new() };
        spec.redirects = vec![Redirect {
            source: source.into(),
            destination: destination.into(),
            status: 308,
            when: Conditions { has, missing: Vec::new() },
            env: Vec::new(),
        }];
        tables.push((RouteTable::compile(&spec).unwrap(), format!("{source} to {destination}")));
    }
    for (clean_urls, trailing_slash) in
        [(true, None), (true, Some(true)), (false, Some(true)), (true, Some(false))]
    {
        let mut spec = DeploySpec::empty(ConfigKind::Vercel);
        spec.url_style = UrlStyle { clean_urls, trailing_slash };
        let named = format!("cleanUrls {clean_urls}, trailingSlash {trailing_slash:?}");
        tables.push((RouteTable::compile(&spec).unwrap(), named));
    }
    tables
});

/// A build output's redirects of the same kind, as `trailingSlash` compiles to one.
static OUTPUT_REDIRECTS: LazyLock<Vec<(OutputRoutes, String)>> = LazyLock::new(|| {
    [("^/(.*)\\/$", "/$1"), ("^(.*)$", "$1"), ("^/old(?<rest>.*)$", "$rest")]
        .into_iter()
        .map(|(src, location)| {
            let entry = RouteEntry {
                src: src.into(),
                status: Some(308),
                headers: [("Location".to_owned(), location.to_owned())].into(),
                ..RouteEntry::default()
            };
            let output = BuildOutput { routes: vec![OutputRoute::Route(entry)], ..BuildOutput::default() };
            (output.compile().0, format!("{src} to {location}"))
        })
        .collect()
});

/// Whether a browser at this site would leave it for `location`: a host after two slashes of either kind, or a scheme, a
/// letter and then letters, digits, `+`, `-` and `.` (`:x` and `a%:x` are pages beside this one).
fn leaves(location: &str) -> bool {
    let slash = |c: Option<char>| matches!(c, Some('/' | '\\'));
    let read: String = location.trim_start().chars().filter(|c| !matches!(c, '\t' | '\n' | '\r')).collect();
    let mut start = read.chars();
    let two = slash(start.next()) && slash(start.next());
    let scheme = read.split_once(':').is_some_and(|(scheme, _)| {
        scheme.starts_with(|c: char| c.is_ascii_alphabetic())
            && scheme.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'))
    });
    two || scheme
}

/// Each redirect any of the tables above answers `path` with, sent with `next`.
fn locations(path: &str, next: &str) -> Vec<(String, String)> {
    let query = [("next".to_owned(), next.to_owned())];
    let request = RouteRequest { path, host: "shop.weft.test", headers: &[], cookies: &[], query: &query };
    let tables =
        REDIRECTS.iter().filter_map(|(table, named)| match table.resolve(&request, |_| false).outcome {
            RouteOutcome::Redirect { location, .. } => Some((location, named.clone())),
            _ => None,
        });
    let outputs = OUTPUT_REDIRECTS.iter().flat_map(|(routes, named)| {
        let OutputResolution { outcome, headers, .. } = routes.resolve("GET", path, |_| false);
        let redirect = match outcome {
            OutputOutcome::Redirect { location, .. } => Some(location),
            _ => None,
        };
        let sent =
            headers.into_iter().filter(|(name, _)| name.eq_ignore_ascii_case("location")).map(|(_, to)| to);
        redirect.into_iter().chain(sent).map(|to| (to, named.clone())).collect::<Vec<_>>()
    });
    tables.chain(outputs).collect()
}

#[test]
fn a_redirect_within_the_site_never_leads_a_visitor_to_another() {
    for (path, next) in [
        ("//evil.example/index.html", "x"),
        ("//evil.example/a/", "x"),
        ("//evil.example/a", "x"),
        ("/\\evil.example/index.html", "x"),
        ("/\\evil.example/a/", "x"),
        ("/old//evil.example/a", "x"),
        ("/old/\\evil.example/a", "x"),
        ("/old/a", "/evil.example"),
        ("/old/a", "%2Fevil.example"),
        ("/old/a", "https://evil.example"),
    ] {
        let sent = locations(path, next);
        assert!(!sent.is_empty(), "{path}");
        for (location, named) in sent {
            assert!(!leaves(&location), "{named}: {path} with next={next} sent to {location}");
        }
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(128))]

    #[test]
    fn no_path_or_query_turns_a_redirect_within_the_site_into_one_off_it(
        path in "(/old)?[/\\\\]{0,3}[a-z.:@%25CF/\\\\]{0,12}(/index|/index.html|.html|/)?",
        next in "[/\\\\a-z:.%25CF]{0,10}",
    ) {
        for (location, named) in locations(&format!("/{path}"), &next) {
            prop_assert!(!leaves(&location), "{}: /{} with next={} sent to {}", named, path, next, location);
        }
    }
}
