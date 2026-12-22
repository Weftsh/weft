use super::*;

#[test]
fn a_cron_reads_as_written_before_commands_and_says_a_command_beside_its_schedule() {
    let old: Cron = serde_json::from_str(r#"{ "path": "/api/nightly", "schedule": "0 3 * * *" }"#).unwrap();
    assert_eq!(old, Cron::path("/api/nightly", "0 3 * * *"));
    let command = Cron::command("node nightly.js", "0 3 * * *");
    let said = serde_json::to_value(&command).unwrap();
    assert_eq!(said, serde_json::json!({ "command": "node nightly.js", "schedule": "0 3 * * *" }));
    assert_eq!(serde_json::from_value::<Cron>(said).unwrap(), command);
}

#[test]
fn matches_branch_globs_the_way_people_write_them() {
    assert!(glob_matches("main", "main"));
    assert!(glob_matches("feature/*", "feature/login"));
    assert!(!glob_matches("feature/*", "feature/a/b"));
    assert!(glob_matches("feature/**", "feature/a/b"));
    assert!(glob_matches("*-preview", "docs-preview"));
    assert!(!glob_matches("release-*", "main"));
}

#[test]
fn survives_a_round_trip_through_json_for_the_router() {
    let mut spec = DeploySpec::empty(ConfigKind::Vercel);
    spec.redirects.push(Redirect {
        env: Vec::new(),
        source: "/a/:b".into(),
        destination: "/c/:b".into(),
        status: 308,
        when: Conditions::default(),
    });
    let timeout = Some(Duration::from_secs(30));
    spec.functions.push(FunctionRule { pattern: "api/*".into(), timeout, ..FunctionRule::default() });
    spec.warn("vercel.json", "regions", "ignored");
    let json = serde_json::to_string(&spec).unwrap();
    assert_eq!(serde_json::from_str::<DeploySpec>(&json).unwrap(), spec);
}

#[test]
fn knows_a_server_weft_hosts_on_node_or_bun_and_keeps_its_functions_from_what_older_routers_read() {
    let mut spec = DeploySpec::empty(ConfigKind::Detected);
    assert!(!spec.hosted_server(), "no web process");
    for (command, hosted) in [
        ("node .weft/server-host.mjs index.js", true),
        ("bun .weft/server-host.mjs src/index.ts", true),
        ("node server.js", false),
        ("npm run start", false),
        (crate::API_HOST_COMMAND, false),
    ] {
        spec.services = vec![Service { name: "web".into(), command: command.into(), kind: ServiceKind::Web }];
        assert_eq!(spec.hosted_server(), hosted, "{command}");
    }
    let found = crate::api_functions::find(&["api/hello.js".to_owned()]).unwrap().unwrap();
    spec.api_in_server = Some(found.api.clone());
    assert_eq!(spec.api_functions(), Some(&found.api));
    let json = serde_json::to_value(&spec).unwrap();
    assert!(json.get("api").is_none(), "a router from before reads `api` as files served beside functions");
    assert_eq!(serde_json::from_value::<DeploySpec>(json).unwrap(), spec);
    spec.api_in_server = None;
    spec.api = Some(found.api.clone());
    assert_eq!(spec.api_functions(), Some(&found.api));
}

#[test]
fn deploys_every_branch_unless_told_otherwise() {
    let mut spec = DeploySpec::empty(ConfigKind::Vercel);
    assert!(spec.deploys_branch("anything"));
    spec.branches.deployments_enabled = false;
    spec.branches.per_branch.insert("main".to_owned(), true);
    assert!(spec.deploys_branch("main"));
    assert!(!spec.deploys_branch("feature/x"));
}
