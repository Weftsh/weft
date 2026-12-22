//! Holds `analyze()` to the grades and path lists the weft.sh tool promises.

use serde_json::json;

use super::*;

#[test]
fn grades_a_fully_supported_config_as_a() {
    let report = analyze(&json!({
        "rewrites": [{ "source": "/a", "destination": "/b" }],
        "headers": [{ "source": "/(.*)", "headers": [{ "key": "X-Frame-Options", "value": "DENY" }] }],
        "cleanUrls": true,
    }));
    assert_eq!(report.grade, CompatibilityGrade::A);
    assert!(report.unsupported.is_empty());
    assert!(report.supported.iter().any(|n| n.path == "rewrites"));
}

#[test]
fn maps_regions_and_function_memory_to_autoscaling() {
    let report = analyze(&json!({
        "regions": ["iad1"],
        "functions": { "api/*.js": { "maxDuration": 30, "memory": 1024 } },
    }));
    assert!(report.mapped.iter().any(|n| n.path == "regions" && n.weft.is_some()));
    assert!(report.mapped.iter().any(|n| n.path == "functions.api/*.js.memory"));
    assert!(report.supported.iter().any(|n| n.path == "functions.api/*.js.maxDuration"));
}

#[test]
fn lists_unknown_keys_and_nested_edge_as_unsupported() {
    let report = analyze(&json!({
        "rewrites": [{ "source": "/(.*)", "destination": "/" }],
        "kv": { "store": "x" },
        "edge": { "regions": ["iad1"] },
        "functions": { "api/edge.ts": { "runtime": "edge" } },
    }));
    let paths: Vec<&str> = report.unsupported.iter().map(|n| n.path.as_str()).collect();
    assert!(paths.contains(&"kv"));
    assert!(paths.contains(&"edge"));
    assert!(paths.contains(&"functions.api/edge.ts.runtime"));
    assert!(matches!(report.grade, CompatibilityGrade::C | CompatibilityGrade::D));
}

#[test]
fn marks_services_as_fatal_grade_f() {
    let report = analyze(&json!({ "services": { "api": { "source": "apps/api" } } }));
    assert_eq!(report.grade, CompatibilityGrade::F);
    assert_eq!(report.fatal.as_ref().map(|n| n.path.as_str()), Some("services"));
}

#[test]
fn never_puts_env_or_domain_values_into_the_report() {
    let secret = "sk_live_SUPER_SECRET_VALUE_do_not_leak";
    let report = analyze(&json!({
        "env": { "DATABASE_URL": secret, "STRIPE_KEY": secret },
        "build": { "env": { "NPM_TOKEN": secret } },
        "images": { "domains": ["cdn.evil.example"], "sizes": [640] },
    }));
    let blob = serde_json::to_string(&report).unwrap();
    assert!(!blob.contains(secret));
    assert!(!blob.contains("cdn.evil.example"));
    assert!(report.supported.iter().any(|n| n.path == "env"));
    assert!(report.supported.iter().any(|n| n.path == "build.env"));
}

#[test]
fn warns_when_related_projects_names_more_than_three() {
    let report = analyze(&json!({ "relatedProjects": ["a", "b", "c", "d", "e"] }));
    assert_eq!(report.warnings.len(), 1);
    assert_eq!(report.warnings[0].path, "relatedProjects");
    assert_eq!(report.grade, CompatibilityGrade::B);
}

/// A deploy lists only its first warnings, and `functions` comes before `relatedProjects`.
#[test]
fn warns_of_related_projects_past_three_however_many_warnings_come_before() {
    let named = |i: usize| (format!("api/{i}.js"), json!({ "memory": 1024 }));
    let functions: serde_json::Map<String, Value> = (0..weft_domain::MOST_WARNINGS).map(named).collect();
    let alone = analyze(&json!({ "functions": functions }));
    assert_eq!((alone.grade, alone.counts.warnings), (CompatibilityGrade::A, 0));
    let report = analyze(&json!({ "functions": functions, "relatedProjects": ["a", "b", "c", "d"] }));
    assert_eq!((report.grade, report.counts.warnings), (CompatibilityGrade::B, 1));
    assert!(report.warnings[0].message.contains(": d not told"), "{}", report.warnings[0].message);
}

/// One long name with thousands of settings under it: 64 KB that was once answered with 149 MB.
#[test]
fn answers_a_file_that_repeats_one_long_name_with_less_than_twice_its_size() {
    let settings: serde_json::Map<String, Value> = (0..4_000).map(|i| (format!("k{i}"), json!(0))).collect();
    let document = json!({ "functions": { "p".repeat(32_000): settings } });
    let asked = document.to_string().len();
    let report = analyze(&document);
    let answered = serde_json::to_string(&report).unwrap().len();
    assert!(answered < 2 * asked, "{asked} bytes were answered with {answered}");
    assert_eq!((report.counts.unsupported, report.unsupported.len()), (4_000, MOST_NOTES));
    assert_eq!(report.unsupported.last().unwrap().path, "(more keys)");
    assert_eq!(report.grade, CompatibilityGrade::D, "graded by every key, listed or not");

    let files = weft_adapter_fakes::MemoryFiles::new(&[("vercel.json", &document.to_string())]);
    let spec = weft_ports::ConfigSource::load(&crate::VercelJson, &files).unwrap().unwrap();
    let said = serde_json::to_string(&spec.warnings).unwrap().len();
    assert!(said < asked, "a deploy of it would say {said} bytes of warnings");
}
