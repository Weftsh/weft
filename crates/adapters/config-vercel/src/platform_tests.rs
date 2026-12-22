use serde_json::Value;
use weft_adapter_fakes::MemoryFiles;
use weft_domain::{Cron, ServiceKind};

use super::*;
use crate::VercelJson;
use crate::schema::KEYWORDS;

weft_testkit::config_source_contract!(PlatformJson, &[("platform.json", "{}")], "platform.json");

fn load(json: &str) -> Result<Option<DeploySpec>, ConfigError> {
    PlatformJson.load(&MemoryFiles::new(&[("platform.json", json)]))
}

fn refused(json: &str) -> String {
    match load(json) {
        Err(ConfigError::Invalid { file, message }) => {
            assert_eq!(file, "platform.json", "{message}");
            message
        }
        other => panic!("{json} gave {other:?}"),
    }
}

/// Every vercel.json key Weft applies, each said once.
const EVERY_APPLIED_KEY: &str = r#"{
    "$schema": "https://weft.sh/schema/platform.json",
    "installCommand": "pnpm i", "buildCommand": "pnpm build", "outputDirectory": "dist", "devCommand": "pnpm dev",
    "framework": "astro", "ignoreCommand": "git diff --quiet HEAD^ HEAD .", "bunVersion": "1.x",
    "rewrites": [{ "source": "/((?!api/).*)", "destination": "/index.html",
                   "has": [{ "type": "header", "key": "x-beta" },
                           { "type": "cookie", "key": "role", "value": { "eq": "admin", "re": "[a-z]+" } }] }],
    "redirects": [{ "source": "/old", "destination": "$SITE_URL/new", "permanent": false, "env": ["SITE_URL"] },
                  { "source": "/gone", "destination": "/", "statusCode": 301, "missing": [{ "type": "host", "value": "a.example" }] }],
    "headers": [{ "source": "/(.*)", "headers": [{ "key": "X-Frame-Options", "value": "DENY" }] }],
    "cleanUrls": true, "trailingSlash": false,
    "crons": [{ "path": "/api/nightly", "schedule": "0 3 * * *" }],
    "functions": { "api/**/*.js": { "maxDuration": 30 } },
    "images": { "sizes": [640, 1080], "formats": ["image/webp"], "domains": ["cdn.example.com"],
                "remotePatterns": [{ "protocol": "https", "hostname": "img.example.com", "pathname": "/u/**" }],
                "minimumCacheTTL": 60 },
    "git": { "deploymentEnabled": { "drafts/*": false } },
    "env": { "SITE_NAME": "Shop" }, "build": { "env": { "NODE_ENV": "production" } },
    "relatedProjects": ["api", "prj_docs"]
}"#;

#[test]
fn reads_how_much_a_request_to_a_function_may_carry_which_vercel_json_has_no_key_for() {
    let text = r#"{ "functions": { "api/upload.ts": { "maxDuration": 30, "maxBodySize": 50 } } }"#;
    let ours = PlatformJson.load(&MemoryFiles::new(&[("platform.json", text)])).unwrap().unwrap();
    assert_eq!(ours.functions[0].most_body, Some(50 * 1024 * 1024));
    assert_eq!(ours.warnings, []);
    let vercel = VercelJson.load(&MemoryFiles::new(&[("vercel.json", text)])).unwrap().unwrap();
    assert_eq!(vercel.functions[0].most_body, None);
    assert_eq!(vercel.warnings[0].key, "functions.api/upload.ts.maxBodySize");
}

#[test]
fn says_every_vercel_json_key_weft_applies_the_same_way() {
    let vercel = VercelJson.load(&MemoryFiles::new(&[("vercel.json", EVERY_APPLIED_KEY)])).unwrap().unwrap();
    assert!(vercel.warnings.is_empty(), "as vercel.json it is all applied: {:?}", vercel.warnings);
    let mut platform = load(EVERY_APPLIED_KEY).unwrap().unwrap();
    assert_eq!(platform.source, ConfigKind::Platform);
    platform.source = ConfigKind::Vercel;
    assert_eq!(platform, vercel, "read by the same code, to the same spec");
}

#[test]
fn reads_processes_by_the_procfiles_rules() {
    let spec = load(r#"{ "processes": { "web": "node server.js", "jobs": "node jobs.js", "release": "node migrate.js" } }"#)
        .unwrap()
        .unwrap();
    let services: Vec<_> =
        spec.services.iter().map(|s| (s.name.as_str(), s.command.as_str(), s.kind)).collect();
    assert_eq!(
        services,
        [("jobs", "node jobs.js", ServiceKind::Worker), ("web", "node server.js", ServiceKind::Web)]
    );
    assert_eq!(spec.build.release_command.as_deref(), Some("node migrate.js"));
    assert!(spec.warnings.is_empty());
}

#[test]
fn stops_at_anything_it_does_not_know_and_says_where() {
    assert_eq!(refused(r#"{ "regions": ["iad1"] }"#), "`regions` is not a key Weft knows");
    assert_eq!(
        refused(r#"{ "redirects": [{ "source": "/a", "destination": "/b", "permanant": true }] }"#),
        "`redirects[0].permanant` is not a key Weft knows"
    );
    assert_eq!(
        refused(r#"{ "functions": { "api/*.js": { "memory": 1024 } } }"#),
        "`functions.api/*.js.memory` is not a key Weft knows"
    );
    assert_eq!(refused(r#"{ "redirects": [{ "source": "/a" }] }"#), "`redirects[0].destination` is required");
    assert_eq!(
        refused(r#"{ "rewrites": [{ "source": "/a", "destinaton": "/b" }] }"#),
        "`rewrites[0].destinaton` is not a key Weft knows",
        "the misspelt key, not the one it was meant to be"
    );
    assert_eq!(refused(r#"{ "cleanUrls": "yes" }"#), "`cleanUrls` must be true or false");
    assert_eq!(refused(r#"{ "framework": 3 }"#), "`framework` must be a string or null");
    assert_eq!(
        refused(r#"{ "functions": { "a.js": { "maxDuration": 0 } } }"#),
        "`functions.a.js.maxDuration` must be at least 1"
    );
    assert_eq!(
        refused(r#"{ "functions": { "a.js": { "maxBodySize": 0 } } }"#),
        "`functions.a.js.maxBodySize` must be at least 1"
    );
    assert_eq!(
        refused(r#"{ "redirects": [{ "source": "/a", "destination": "/b", "statusCode": 300 }] }"#),
        "`redirects[0].statusCode` must be one of 301, 302, 303, 307, 308"
    );
    assert_eq!(refused(r#"{ "processes": { "web": 1 } }"#), "`processes.web` must be a string");
    assert_eq!(refused(r#"{ "processes": { "web": "" } }"#), "`processes.web` must not be empty");
    assert_eq!(refused(r#"{ "processes": { "web": "  " } }"#), "`processes.web` has no command");
    assert_eq!(
        refused(r#"{ "processes": { "web worker": "node w.js" } }"#),
        "`processes.web worker` is not a name of letters, digits, `_` or `-`"
    );
    assert_eq!(refused(r#"["processes"]"#), "`(top level)` must be an object");
    assert!(refused("{ nope").starts_with("is not valid JSON"));
}

#[test]
fn runs_a_command_on_a_schedule_from_crons_and_from_a_cron_process() {
    let spec = load(
        r#"{ "crons": [{ "path": "/api/ping", "schedule": "*/5 * * * *" },
                     { "command": " node nightly.js ", "schedule": "0  3 * * *" }],
             "processes": { "web": "node server.js", "cron-digest": "0 8 * * 1 node digest.js" } }"#,
    )
    .unwrap()
    .unwrap();
    assert_eq!(
        spec.crons,
        [
            Cron::path("/api/ping", "*/5 * * * *"),
            Cron::command("node nightly.js", "0 3 * * *"),
            Cron::command("node digest.js", "0 8 * * 1")
        ]
    );
    assert_eq!(spec.services.len(), 1, "the cron process is no worker: {:?}", spec.services);
}

#[test]
fn a_cron_has_a_path_or_a_command_and_never_both() {
    let both = r#"{ "crons": [{ "path": "/a", "command": "node a.js", "schedule": "0 3 * * *" }] }"#;
    assert_eq!(refused(both), "`crons[0]` has both `path` and `command`: give it one");
    assert_eq!(
        refused(r#"{ "crons": [{ "schedule": "0 3 * * *" }] }"#),
        "`crons[0]` needs a `path` or a `command`"
    );
    assert_eq!(
        refused(r#"{ "crons": [{ "command": " ", "schedule": "0 3 * * *" }] }"#),
        "`crons[0].command` must not be empty"
    );
    let unread = refused(r#"{ "processes": { "cron": "0 3 * * MON node a.js" } }"#);
    let said = "`processes.cron` has a schedule Weft cannot read: `0 3 * * MON` is not a cron schedule";
    assert!(unread.starts_with(said), "{unread}");
}

#[test]
fn names_itself_in_what_the_shared_reader_says() {
    let message = refused(r#"{ "crons": [{ "path": "/api/x", "schedule": "61 * * * *" }] }"#);
    assert!(message.starts_with("`crons[0].schedule`"), "{message}");
}

#[test]
fn warns_of_a_variable_whose_name_says_it_is_a_secret_but_not_of_one_made_public_on_purpose() {
    let spec = load(
        r#"{ "env": { "API_TOKEN": "x", "SITE_NAME": "Shop", "NEXT_PUBLIC_MAPS_KEY": "pk" },
             "build": { "env": { "db_password": "x", "STRIPE_KEY": "x", "KEYBOARD": "us" } } }"#,
    )
    .unwrap()
    .unwrap();
    let warned: Vec<_> = spec.warnings.iter().map(|w| (w.file.as_str(), w.key.as_str())).collect();
    assert_eq!(
        warned,
        [
            ("platform.json", "env.API_TOKEN"),
            ("platform.json", "build.env.STRIPE_KEY"),
            ("platform.json", "build.env.db_password")
        ]
    );
    assert!(spec.warnings.iter().all(|w| w.message.contains("weft env set")));
}

/// Walks every schema inside `schema`, failing on a keyword the checker does not read or describe.
fn known(schema: &Value, at: &str) {
    for (keyword, value) in schema.as_object().unwrap() {
        assert!(
            KEYWORDS.contains(&keyword.as_str()),
            "{at} uses `{keyword}`, which the checker does not know"
        );
        match keyword.as_str() {
            "properties" | "$defs" => {
                for (name, inner) in value.as_object().unwrap() {
                    known(inner, &format!("{at}.{name}"));
                }
            }
            "items" | "additionalProperties" if value.is_object() => known(value, &format!("{at}.{keyword}")),
            _ => {}
        }
    }
}

#[test]
fn its_schema_uses_only_what_the_checker_holds_a_deploy_to() {
    let schema: Value = serde_json::from_str(SCHEMA).unwrap();
    known(&schema, "(schema)");
    assert_eq!(
        schema["$id"], "https://weft.sh/schema/platform.json",
        "what `$schema` names, and weft.sh serves"
    );
    let mut naming_it = load(r#"{ "$schema": "https://weft.sh/schema/platform.json" }"#).unwrap().unwrap();
    assert!(std::mem::take(&mut naming_it.warnings).is_empty());
}

#[test]
fn names_related_projects_as_vercel_json_does_and_says_what_is_past_three() {
    let spec = load(r#"{ "relatedProjects": ["api", "prj_docs"] }"#).unwrap().unwrap();
    assert_eq!(spec.related_projects, ["api", "prj_docs"]);
    let spec = load(r#"{ "relatedProjects": ["a", "b", "c", "d"] }"#).unwrap().unwrap();
    assert_eq!(spec.related_projects, ["a", "b", "c"]);
    assert_eq!(
        (spec.warnings[0].file.as_str(), spec.warnings[0].key.as_str()),
        ("platform.json", "relatedProjects")
    );
    assert!(refused(r#"{ "relatedProjects": "api" }"#).contains("relatedProjects"));
    assert!(refused(r#"{ "relatedProjects": [7] }"#).contains("relatedProjects"));
}
