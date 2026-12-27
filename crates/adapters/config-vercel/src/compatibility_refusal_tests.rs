//! Holds the report to what a deploy refuses of a `vercel.json`, in its words, and to what it must never repeat.

use serde_json::{Value, json};
use weft_adapter_fakes::MemoryFiles;
use weft_domain::RouteTable;
use weft_ports::{ConfigError, ConfigSource};

use super::super::{CompatibilityGrade, CompatibilityReport, analyze};

/// What a deploy that reads `document` stops with: its keys read, then its routes compiled, as `resolve_config` does.
fn deploy_refuses(document: &Value) -> Option<String> {
    let files = MemoryFiles::new(&[("vercel.json", &document.to_string())]);
    match crate::VercelJson.load(&files) {
        Err(ConfigError::Invalid { message, .. }) => Some(message),
        Ok(spec) => RouteTable::compile(&spec.unwrap()).err().map(|refused| refused.to_string()),
    }
}

fn paths(notes: &[crate::FeatureNote]) -> Vec<&str> {
    notes.iter().map(|note| note.path.as_str()).collect()
}

fn fatal(report: &CompatibilityReport) -> (&str, &str) {
    let fatal = report.fatal.as_ref().unwrap_or_else(|| panic!("graded {:?}", report.grade));
    (&fatal.path, &fatal.message)
}

/// A value of each supported key that a deploy refuses.
fn refused_for(key: &str) -> Value {
    match key {
        "buildCommand" | "installCommand" | "devCommand" | "ignoreCommand" | "framework" => json!(1),
        "outputDirectory" => json!("../dist"),
        "bunVersion" => json!("2.x"),
        "rewrites" | "redirects" | "headers" => json!([{ "source": "/a" }]),
        "cleanUrls" | "trailingSlash" => json!("yes"),
        "crons" => json!([{ "path": "/a", "schedule": "daily" }]),
        "functions" => json!({ "api/*.js": { "maxDuration": "long" } }),
        "images" => json!({ "sizes": ["wide"] }),
        "git" => json!({ "deploymentEnabled": "no" }),
        "build" => json!({ "env": { "A": 1 } }),
        "env" => json!({ "A": 1 }),
        "relatedProjects" => json!("a"),
        other => panic!("catalog lists supported key `{other}` with no refused sample"),
    }
}

#[test]
fn grades_every_supported_key_f_when_a_deploy_refuses_its_value() {
    for key in &super::super::compatibility_catalog::catalog().supported {
        let document = json!({ key: refused_for(key), "kv": {}, "regions": ["iad1"] });
        let refused =
            deploy_refuses(&document).unwrap_or_else(|| panic!("a deploy takes the sample of {key}"));
        let report = analyze(&document);
        assert_eq!(fatal(&report), (key.as_str(), refused.as_str()));
        assert_eq!(report.grade, CompatibilityGrade::F, "{key}");
        assert!(report.summary.contains(&refused), "{}", report.summary);
        assert!(report.supported.is_empty(), "{key} is refused and listed: {:?}", report.supported);
        assert_eq!((paths(&report.unsupported), paths(&report.mapped)), (vec!["kv"], vec!["regions"]));
    }
}

/// weft.sh/privacy says that the names of settings Weft does not support are sent, and no other.
#[test]
fn counts_a_refused_key_only_when_weft_does_not_support_it() {
    let counted = |document: Value| analyze(&document).fatal.unwrap().counted;
    assert_eq!(counted(json!({ "functions": { "api/b.js": "edge" } })), None);
    assert_eq!(counted(json!({ "rewrites": [{ "source": "/(", "destination": "/b" }] })), None);
    assert_eq!(counted(json!({ "services": { "api": {} } })).as_deref(), Some("services"));
}

/// Whoever mends the refused key meets these next.
#[test]
fn names_what_is_ignored_inside_a_key_a_deploy_refuses() {
    let functions = json!({
        "api/a.js": { "maxDuration": "long", "runtime": "edge", "memory": 1024 },
        "api/b.js": "edge",
    });
    for (key, value, ignored) in [
        ("functions", functions, vec!["functions.api/a.js.runtime", "functions.api/b.js"]),
        ("images", json!({ "sizes": ["wide"], "loader": "a" }), vec!["images.loader"]),
        ("git", json!({ "deploymentEnabled": "no", "autoAlias": true }), vec!["git.autoAlias"]),
        ("build", json!({ "env": { "A": 1 }, "image": "a" }), vec!["build.image"]),
    ] {
        let report = analyze(&json!({ key: value }));
        assert_eq!(fatal(&report).0, key);
        assert_eq!(paths(&report.unsupported), ignored);
        assert!(report.supported.is_empty() && report.mapped.is_empty(), "{key} is refused: {report:?}");
    }
}

#[test]
fn names_the_key_of_a_route_pattern_a_deploy_refuses() {
    for (key, rule) in [
        ("headers", json!({ "source": "/(", "headers": [] })),
        ("redirects", json!({ "source": "/(", "destination": "/b" })),
        ("rewrites", json!({ "source": "/{a}", "destination": "/b" })),
    ] {
        let document = json!({ key: [rule], "cleanUrls": true });
        let report = analyze(&document);
        assert_eq!(fatal(&report), (key, deploy_refuses(&document).unwrap().as_str()));
        assert_eq!(paths(&report.supported), ["cleanUrls"]);
    }
}

/// `services`, then each key as it is read, then the routes in the order the router compiles them.
#[test]
fn names_the_refusal_a_deploy_stops_at_first() {
    let mut document = json!({
        "services": { "api": {} },
        "crons": [{ "path": "/a", "schedule": "daily" }],
        "relatedProjects": "a",
        "headers": [{ "source": "/(", "headers": [] }],
        "redirects": [{ "source": "/((", "destination": "/b" }],
        "rewrites": [{ "source": "/(((", "destination": "/b" }],
    });
    for key in ["services", "crons", "relatedProjects", "headers", "redirects", "rewrites"] {
        let report = analyze(&document);
        assert_eq!(fatal(&report).0, key);
        if key != "services" {
            assert_eq!(fatal(&report).1, deploy_refuses(&document).unwrap());
        }
        let others = document.as_object().unwrap().keys().filter(|other| *other != key).count();
        assert_eq!(report.counts.supported + report.counts.unsupported, others, "{key}: the rest is graded");
        document.as_object_mut().unwrap().remove(key);
    }
}

#[test]
fn never_repeats_a_value_that_may_be_private() {
    let marker = "MARKER-do-not-repeat";
    let held = json!({
        "env": { "A": marker },
        "build": { "env": { "A": marker } },
        "images": { "domains": [marker], "remotePatterns": [{ "hostname": marker }] },
    });
    let rule =
        |has: Value| json!([{ "source": "/a", "destination": format!("https://{marker}/"), "has": [has] }]);
    let refused = [
        ("env", json!({ "A": marker, "B": 1 })),
        ("build", json!({ "env": { "A": marker, "B": [marker] } })),
        ("images", json!({ "domains": [marker, 1] })),
        ("images", json!({ "remotePatterns": [{ "hostname": marker, "protocol": marker }] })),
        ("images", json!({ "remotePatterns": [{ "hostname": marker.repeat(20) }] })),
        ("redirects", rule(json!({ "type": "host", "value": format!("\\k<{marker}>") }))),
        ("rewrites", rule(json!({ "type": "header", "key": "a", "value": format!("\\p{{{marker}}}") }))),
        (
            "redirects",
            rule(json!({ "type": "cookie", "key": "a", "value": { "re": format!("[[:{marker}:]](") } })),
        ),
        ("rewrites", rule(json!({ "type": "host", "value": { marker: "a" } }))),
        ("rewrites", rule(json!({ "type": "host", "value": { "gt": marker } }))),
        ("redirects", rule(json!({ "type": marker, "value": marker }))),
        (
            "headers",
            json!([{ "source": "/a", "headers": [], "missing": [{ "type": "host", "value": format!("{marker}(") }] }]),
        ),
    ];
    for (key, value) in refused {
        let mut document = held.clone();
        document[key] = value;
        assert!(deploy_refuses(&document).is_some(), "a deploy takes {document}");
        let report = analyze(&document);
        assert_eq!(fatal(&report).0, key, "{document}");
        let said = serde_json::to_string(&report).unwrap();
        assert!(!said.contains(marker), "{said}");
    }
}

#[test]
fn says_a_refused_condition_without_its_value() {
    let has = |value: Value| json!([{ "source": "/a", "destination": "/b", "has": [{ "type": "host", "value": value }] }]);
    let pattern = analyze(&json!({ "rewrites": has(json!("acme.example(")) }));
    assert_eq!(fatal(&pattern).1, "`/a`: condition value: not a pattern Weft can read");
    let test = analyze(&json!({ "rewrites": has(json!({ "acme.example": "a" })) }));
    let said = "`rewrites[0].has[0]` cannot be read: its value has a test Vercel does not name";
    assert_eq!(fatal(&test).1, said);
}

#[test]
fn keeps_a_refusal_short_however_long_the_names_and_values_are() {
    let long = "p".repeat(20_000);
    for document in [
        json!({ "crons": [{ "path": "/a", "schedule": long }] }),
        json!({ "outputDirectory": format!("../{long}") }),
        json!({ "bunVersion": long }),
        json!({ "env": { long.as_str(): 1 } }),
        json!({ "functions": { long.as_str(): { "maxDuration": "a" } } }),
        json!({ "git": { "deploymentEnabled": { long.as_str(): 1 } } }),
        json!({ "redirects": [{ "source": format!("/{long}("), "destination": "/" }] }),
        json!({ "headers": [{ "source": format!("/({long}[)"), "headers": [] }] }),
    ] {
        let report = analyze(&document);
        let said = fatal(&report).1.chars().count();
        assert!(said <= 501, "{said} characters of {}", fatal(&report).0);
    }
    let report = analyze(&json!({ "redirects": [{ "source": format!("/{long}("), "destination": "/" }] }));
    assert!(fatal(&report).1.ends_with("a `(` is never closed"), "the reason is kept: {}", fatal(&report).1);
}

/// 64 KB of `(\w{100})` took a minute to compile (25 December 2026), and anyone may post it.
#[test]
fn leaves_patterns_that_take_long_to_compile_and_says_so() {
    let rule = json!({ "source": "/(\\w{100})", "destination": "/" });
    let report = analyze(&json!({ "rewrites": vec![rule; 1_500], "cleanUrls": true }));
    assert_eq!((report.grade, paths(&report.warnings)), (CompatibilityGrade::B, vec!["rewrites"]));
    assert!(
        report.warnings[0].message.contains("may still refuse a route"),
        "{}",
        report.warnings[0].message
    );
    let rules: Vec<Value> = (0..1_000)
        .map(|i| json!({ "source": format!("/{i}/:year(\\d{{4}})/:slug*"), "destination": "/:slug*" }))
        .collect();
    assert_eq!(analyze(&json!({ "redirects": rules })).grade, CompatibilityGrade::A, "a large honest file");
}

/// Each was counted as next to nothing and took seconds, or all the memory there is (25 December 2026).
#[test]
fn leaves_patterns_whose_text_does_not_say_how_long_they_take() {
    let host = |value: String| json!({ "type": "host", "value": value });
    let given = |has: Vec<Value>| json!({ "source": "/a", "destination": "/b", "has": has });
    let any_case = "(?i)[\\^A-\u{10ffff}]";
    let behind = format!("{}a{}", "(?<=".repeat(12), "+)b".repeat(12));
    let again = |item: &str| vec![given(vec![host(format!("(?i)[!-\u{10ffff}{}]", item.repeat(1_000)))])];
    let files = [
        ("a property again and again in one class", again("\\p{Any}")),
        ("one class less another again and again", again("--a")),
        ("conditions in any case", vec![given(vec![host(any_case.to_owned()); 1_400])]),
        (
            "sources in any case",
            vec![json!({ "source": format!("/({any_case})"), "destination": "/b" }); 1_000],
        ),
        ("one look-behind in another", vec![given(vec![host(behind)])]),
    ];
    for (name, redirects) in files {
        let report = analyze(&json!({ "redirects": redirects }));
        assert_eq!(
            (report.grade, paths(&report.warnings)),
            (CompatibilityGrade::B, vec!["redirects"]),
            "{name}"
        );
    }
}

/// A number in a class counts nothing, and counts side by side add up: one such rule was "too much to check".
#[test]
fn reads_the_patterns_people_write_with_counts_in_them() {
    let sources = [
        "/blog/:date([0-9]{4}-[0-9]{2}-[0-9]{2})",
        "/u/:id([0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12})",
        "/p/:slug([a-zA-Z0-9_-]{1,64})",
    ];
    for source in sources {
        let rules: Vec<Value> = (0..200)
            .map(|i| json!({ "source": format!("/{i}{source}"), "destination": "/", "permanent": true }))
            .collect();
        let report = analyze(&json!({ "redirects": rules }));
        assert_eq!((report.grade, paths(&report.warnings)), (CompatibilityGrade::A, vec![]), "{source}");
    }
}

/// The second was "too much to check" by itself, and a deploy takes it.
#[test]
fn reads_the_patterns_people_write_for_any_case() {
    for (value, times) in
        [("(?i)[\\w.-]+\\.example\\.com", 100), ("(?i)\\w{1,100}", 1), ("(?i)[a-z0-9-]{1,63}", 100)]
    {
        let rule =
            json!({ "source": "/a", "destination": "/b", "has": [{ "type": "host", "value": value }] });
        let report = analyze(&json!({ "rewrites": vec![rule; times] }));
        assert_eq!((report.grade, paths(&report.warnings)), (CompatibilityGrade::A, vec![]), "{value}");
    }
}
