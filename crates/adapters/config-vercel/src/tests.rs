use std::time::Duration;

use weft_adapter_fakes::MemoryFiles;
use weft_domain::{Conditions, Cron, KeyTest, Rewrite, RouteCondition};

use super::*;

weft_testkit::config_source_contract!(VercelJson, &[("vercel.json", "{}")], "vercel.json");

fn load(json: &str) -> Result<Option<DeploySpec>, ConfigError> {
    VercelJson.load(&MemoryFiles::new(&[("vercel.json", json)]))
}

fn spec(json: &str) -> DeploySpec {
    load(json).unwrap().unwrap()
}

fn warned_keys(spec: &DeploySpec) -> Vec<&str> {
    spec.warnings.iter().map(|w| w.key.as_str()).collect()
}

#[test]
fn honours_build_settings_as_written() {
    let s = spec(
        r#"{"buildCommand": "pnpm build", "installCommand": "pnpm i", "outputDirectory": "dist",
            "devCommand": "pnpm dev", "framework": "astro"}"#,
    );
    assert_eq!(s.build.build_command.as_deref(), Some("pnpm build"));
    assert_eq!(s.build.install_command.as_deref(), Some("pnpm i"));
    assert_eq!(s.build.output_directory, Some("dist".into()));
    assert_eq!(s.build.dev_command.as_deref(), Some("pnpm dev"));
    assert_eq!(s.build.framework.as_deref(), Some("astro"));
    assert!(s.warnings.is_empty());
}

#[test]
fn reads_an_output_directory_however_it_is_written_and_refuses_one_outside_the_project() {
    let read = |folder: &str| load(&serde_json::json!({ "outputDirectory": folder }).to_string());
    for (written, folder) in [("./dist", "dist"), ("dist/", "dist"), ("/dist", "dist"), (".", "."), ("", ".")]
    {
        let build = read(written).unwrap().unwrap().build;
        assert_eq!(build.output_directory.map(String::from).as_deref(), Some(folder), "`{written}`");
    }
    for outside in ["../dist", "dist/../..", ".git", "di\\st"] {
        let refused = read(outside).unwrap_err().to_string();
        let says = format!("must be a folder inside the project's, such as `dist`, which `{outside}` is not");
        assert!(refused.contains("outputDirectory") && refused.contains(&says), "{refused}");
    }
}

#[test]
fn keeps_rewrites_and_redirects_in_order_with_vercels_status_codes() {
    let s = spec(
        r#"{"rewrites": [{"source": "/blog/:slug", "destination": "/news/:slug"}],
            "redirects": [{"source": "/old", "destination": "/new"},
                          {"source": "/tmp", "destination": "/t", "permanent": false},
                          {"source": "/a", "destination": "/b", "statusCode": 301}]}"#,
    );
    let statuses: Vec<u16> = s.redirects.iter().map(|r| r.status).collect();
    assert_eq!(statuses, [308, 307, 301]);
    let sources: Vec<&str> = s.redirects.iter().map(|r| r.source.as_str()).collect();
    assert_eq!(sources, ["/old", "/tmp", "/a"]);
    assert_eq!(
        s.rewrites,
        [Rewrite {
            env: Vec::new(),
            source: "/blog/:slug".to_owned(),
            destination: "/news/:slug".to_owned(),
            when: Conditions::default()
        }]
    );
}

#[test]
fn a_rewrite_that_is_neither_a_path_nor_an_https_url_deploys_as_a_path_and_says_so() {
    let to = |destination: &str| {
        load(&format!(
            r#"{{"rewrites": [{{"source": "/a/:path*", "destination": "{destination}", "env": ["API"]}}]}}"#
        ))
    };
    for fine in [
        "/b/:path*",
        "/proxy/https://example.com/:path*",
        "https://api.example.com/:path*",
        "http://api.example.com",
        "HTTPS://api.example.com",
        "https://:tenant.example.com/",
        "$API/:path*",
        "//b",
    ] {
        assert_eq!(warned_keys(&to(fine).unwrap().unwrap()), Vec::<&str>::new(), "{fine}");
    }
    for relative in [
        "index.html",
        ":path*",
        "$1",
        "$OTHER/x",
        "@192.0.2.7/$1",
        ":80@192.0.2.7/$1",
        "ftp://files.example.com/a",
    ] {
        let read = to(relative).unwrap().unwrap();
        assert_eq!(warned_keys(&read), ["rewrites[0].destination"], "{relative}");
        assert!(read.warnings[0].message.ends_with(&format!("`/{relative}`")), "{:?}", read.warnings);
    }
}

#[test]
fn keeps_has_and_missing_conditions_on_routes() {
    let s = spec(
        r#"{"rewrites": [{"source": "/(.*)", "destination": "/mobile/$1",
            "has": [{"type": "header", "key": "x-mobile", "value": "1"}],
            "missing": [{"type": "cookie", "key": "desktop"}]}]}"#,
    );
    let when = &s.rewrites[0].when;
    assert_eq!(
        when.has,
        [RouteCondition {
            field: "header".to_owned(),
            key: Some("x-mobile".to_owned()),
            value: Some("1".to_owned()),
            tests: Vec::new(),
        }]
    );
    assert_eq!(when.missing[0].field, "cookie");
}

#[test]
fn reads_a_condition_value_written_as_tests_rather_than_dropping_it() {
    let s = spec(
        r#"{"redirects": [{"source": "/admin", "destination": "/login",
            "missing": [{"type": "cookie", "key": "role", "value": {"eq": "admin"}}],
            "has": [{"type": "header", "key": "x-version", "value": {"gte": 2, "re": "\\d+"}}]}]}"#,
    );
    let when = &s.redirects[0].when;
    assert_eq!(
        when.missing,
        [RouteCondition {
            field: "cookie".to_owned(),
            key: Some("role".to_owned()),
            value: None,
            tests: vec![KeyTest::Eq("admin".to_owned())],
        }]
    );
    assert_eq!(when.has[0].tests, [KeyTest::AtLeast("2".to_owned())]);
    assert_eq!(when.has[0].value.as_deref(), Some("\\d+"));
    let refused = |has: &str| {
        let text = format!(r#"{{"rewrites": [{{"source": "/a", "destination": "/b", "has": [{has}]}}]}}"#);
        load(&text).err().map(|e| e.to_string())
    };
    let unknown = refused(r#"{"type": "cookie", "key": "role", "value": {"is": "admin"}}"#).unwrap();
    assert!(unknown.contains("`rewrites[0].has[0]` cannot be read") && unknown.contains("`is`"), "{unknown}");
    assert!(refused(r#"{"type": "host"}"#).is_some());
    assert!(refused(r#"{"type": "path", "key": "a"}"#).is_some());
}

#[test]
fn reads_headers_clean_urls_and_trailing_slashes() {
    let s = spec(
        r#"{"headers": [{"source": "/(.*)", "headers": [{"key": "X-Frame-Options", "value": "DENY"}]}],
            "cleanUrls": true, "trailingSlash": false}"#,
    );
    assert_eq!(s.headers[0].headers, [("X-Frame-Options".to_owned(), "DENY".to_owned())]);
    assert!(s.url_style.clean_urls);
    assert_eq!(s.url_style.trailing_slash, Some(false));
}

#[test]
fn turns_crons_into_scheduled_requests() {
    let s = spec(r#"{"crons": [{"path": "/api/cleanup", "schedule": "0 5 * * *"}]}"#);
    assert_eq!(s.crons, [Cron::path("/api/cleanup", "0 5 * * *")]);
}

#[test]
fn maps_max_duration_and_warns_about_memory_and_regions() {
    let s = spec(r#"{"functions": {"api/*.js": {"maxDuration": 30, "memory": 1024}}, "regions": ["iad1"]}"#);
    assert_eq!(s.functions[0].timeout, Some(Duration::from_secs(30)));
    assert_eq!(warned_keys(&s), ["functions.api/*.js.memory", "regions"]);
    assert!(s.warnings[1].message.contains("autoscaling decides placement"));
}

#[test]
fn maps_supports_cancellation_as_vercel_spells_it() {
    let s = spec(r#"{"functions": {"api/ai.js": {"supportsCancellation": true}, "api/*.js": {}}}"#);
    let of = |pattern: &str| s.functions.iter().find(|rule| rule.pattern == pattern).unwrap().cancels;
    assert_eq!((of("api/ai.js"), of("api/*.js")), (Some(true), None));
    assert!(s.warnings.is_empty(), "{:?}", s.warnings);
    let refused = load(r#"{"functions": {"api/ai.js": {"supportsCancellation": "yes"}}}"#).unwrap_err();
    assert!(refused.to_string().contains("supportsCancellation` must be true or false"), "{refused}");
}

#[test]
fn honours_deployment_switches_per_branch_and_the_ignore_command() {
    let s = spec(
        r#"{"git": {"deploymentEnabled": {"main": true, "experiments/*": false}},
            "ignoreCommand": "git diff --quiet HEAD^ HEAD ./"}"#,
    );
    assert!(s.deploys_branch("main"));
    assert!(!s.deploys_branch("experiments/x"));
    assert!(s.deploys_branch("feature/y"));
    assert_eq!(s.branches.ignore_command.as_deref(), Some("git diff --quiet HEAD^ HEAD ./"));
    assert!(!spec(r#"{"git": {"deploymentEnabled": false}}"#).deploys_branch("main"));
}

#[test]
fn reads_the_bun_an_app_runs_on() {
    assert_eq!(spec(r#"{"bunVersion": "1.x"}"#).build.bun, Some(1));
    assert_eq!(spec(r#"{"bunVersion": null}"#).build.bun, None);
    assert_eq!(spec("{}").build.bun, None);
    assert!(warned_keys(&spec(r#"{"bunVersion": "1.x"}"#)).is_empty());
}

#[test]
fn reads_image_settings_for_the_optimiser() {
    let s = spec(
        r#"{"images": {"sizes": [640, 1080], "domains": ["cdn.example.com"],
            "remotePatterns": [{"protocol": "https", "hostname": "img.example.com"}],
            "minimumCacheTTL": 60, "formats": ["image/webp"], "dangerouslyAllowSVG": true}}"#,
    );
    let images = s.images.as_ref().unwrap();
    assert_eq!(images.sizes, [640, 1080]);
    let hosts: Vec<&str> = images.remote.iter().map(|p| p.hostname.as_str()).collect();
    assert_eq!(hosts, ["cdn.example.com", "img.example.com"]);
    assert_eq!(images.remote[1].protocol.as_deref(), Some("https"));
    assert_eq!(images.minimum_cache_ttl, Some(Duration::from_secs(60)));
    assert_eq!(warned_keys(&s), ["images.dangerouslyAllowSVG"]);
}

#[test]
fn takes_a_remote_pattern_as_long_as_vercel_does_and_refuses_a_longer_one() {
    let read = |key: &str, length: usize| {
        let mut pattern = serde_json::json!({ "hostname": "img.example.com" });
        pattern[key] = "a".repeat(length).into();
        load(&serde_json::json!({ "images": { "remotePatterns": [pattern] } }).to_string())
    };
    for key in ["hostname", "pathname"] {
        assert!(read(key, 256).is_ok(), "{key}");
        let refused = read(key, 257).unwrap_err().to_string();
        let says = format!("`images.remotePatterns[0].{key}` must be at most 256 characters");
        assert!(refused.contains(&says), "{refused}");
    }
}

#[test]
fn gives_build_env_to_the_build_and_env_to_the_running_app_as_vercel_does() {
    let s = spec(r#"{"build": {"env": {"A": "1"}}, "env": {"B": "2"}}"#);
    assert_eq!(s.build.env.iter().collect::<Vec<_>>(), [(&"A".to_owned(), &"1".to_owned())]);
    assert_eq!(s.env.iter().collect::<Vec<_>>(), [(&"B".to_owned(), &"2".to_owned())]);
}

#[test]
fn lists_every_key_it_does_not_apply_and_carries_on() {
    let s = spec(
        r#"{"$schema": "https://openapi.vercel.sh/vercel.json", "routes": [], "public": true, "buildCommand": "make"}"#,
    );
    assert_eq!(warned_keys(&s), ["public", "routes"]);
    assert_eq!(s.build.build_command.as_deref(), Some("make"));
}

#[test]
fn stops_a_project_of_several_services_and_says_to_deploy_each_as_a_project_of_its_own() {
    let services = r#"{"services": {"frontend": {"root": "frontend/", "framework": "nextjs"},
        "backend": {"root": "backend/", "entrypoint": "main:app"}},
        "rewrites": [{"source": "/api/(.*)", "destination": {"service": "backend"}}]}"#;
    let Err(ConfigError::Invalid { file, message }) = load(services) else { panic!("{services} deployed") };
    assert_eq!(file, "vercel.json");
    assert_eq!(
        message,
        "`services` names several services (backend, frontend), which Weft does not deploy from one repository yet. \
         Deploy each service as a project of its own, with its `root` as the project's root directory"
    );
}

#[test]
fn stops_with_the_key_path_when_a_supported_key_is_malformed() {
    let message = |json: &str| match load(json) {
        Err(ConfigError::Invalid { message, .. }) => message,
        other => panic!("{json} gave {other:?}"),
    };
    assert_eq!(message(r#"{"cleanUrls": "yes"}"#), "`cleanUrls` must be true or false");
    assert_eq!(
        message(r#"{"rewrites": [{"source": "/a", "destination": "/$A", "env": "A"}]}"#),
        "`rewrites[0].env` must be a list of variable names"
    );
    assert_eq!(
        message(r#"{"rewrites": [{"source": "/a"}]}"#),
        "`rewrites[0].destination` is required and must be a string"
    );
    assert_eq!(
        message(r#"{"redirects": [{"source": "/a", "destination": "/b", "statusCode": 200}]}"#),
        "`redirects[0].statusCode` must be 301, 302, 303, 307 or 308"
    );
    assert_eq!(
        message(r#"{"crons": [{"path": "api", "schedule": "* * * * *"}]}"#),
        "`crons[0].path` must start with `/`"
    );
    assert_eq!(
        message(r#"{"crons": [{"path": "/a", "schedule": "daily"}]}"#),
        "`crons[0].schedule` `daily` is not a cron schedule: it has 1 fields, and a schedule has five"
    );
    assert_eq!(
        message(r#"{"crons": [{"path": "/a", "schedule": "0 9 * * MON"}]}"#),
        "`crons[0].schedule` `0 9 * * MON` is not a cron schedule: day of week: `MON` is not a number (names \
         such as MON or JAN are not supported)"
    );
    assert_eq!(message("[]"), "`(top level)` must be an object");
    assert_eq!(
        message(r#"{"bunVersion": "2.x"}"#),
        "`bunVersion` must name a Bun Weft runs, as `1.x` does: `2.x` allows no release of Bun 1, the only Bun Vercel \
         and Weft run"
    );
    assert_eq!(message(r#"{"bunVersion": 1}"#), "`bunVersion` must be a string");
}

#[test]
fn keeps_the_variables_a_rewrite_or_redirect_fills_and_says_a_name_it_cannot_fill() {
    let s = spec(
        r#"{"rewrites": [{"source": "/docs/:p*", "destination": "$DOCS_ORIGIN/:p*", "env": ["DOCS_ORIGIN"]}],
            "redirects": [{"source": "/old", "destination": "$SITE/new", "env": ["SITE", "2FAST", "a-b"]}]}"#,
    );
    assert_eq!(s.rewrites[0].env, ["DOCS_ORIGIN"]);
    assert_eq!(s.redirects[0].env, ["SITE"]);
    let said: Vec<(&str, &str)> = s.warnings.iter().map(|w| (w.key.as_str(), w.message.as_str())).collect();
    assert_eq!(
        said,
        [
            ("redirects[0].env", "`2FAST` is not a name `$` can say, so it is never filled"),
            ("redirects[0].env", "`a-b` is not a name `$` can say, so it is never filled"),
        ]
    );
}

#[test]
fn reads_related_projects_and_leaves_past_vercels_three_saying_so() {
    let s = spec(r#"{"relatedProjects": ["prj_api", "docs"]}"#);
    assert_eq!(s.related_projects, ["prj_api", "docs"]);
    assert!(s.warnings.is_empty());
    let s = spec(r#"{"relatedProjects": ["a", "b", "c", "d", "e"]}"#);
    assert_eq!(s.related_projects, ["a", "b", "c"]);
    assert_eq!(s.warnings[0].key, "relatedProjects");
    assert_eq!(s.warnings[0].message, "names more than Vercel's 3: d, e not told to the deploy");
    let refused = VercelJson.load(&MemoryFiles::new(&[("vercel.json", r#"{"relatedProjects": [7]}"#)]));
    assert!(
        matches!(refused, Err(ConfigError::Invalid { message, .. }) if message.contains("relatedProjects[0]"))
    );
}
