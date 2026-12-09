use weft_domain::{ApiFunction, ApiFunctions, ConfigKind, Service, ServiceKind, Toolchain};
use weft_testkit::TempDir;

use super::*;

/// A Next.js deploy whose functions in `api/` run in its own server, on Node `node` when it names one.
fn beside_nextjs(node: Option<&str>) -> DeploySpec {
    let mut spec = DeploySpec::empty(ConfigKind::Detected);
    spec.build.framework = Some("nextjs".to_owned());
    spec.services.push(Service {
        name: "web".to_owned(),
        command: "npm run start".to_owned(),
        kind: ServiceKind::Web,
    });
    let function = ApiFunction { name: "api/hello".to_owned(), file: "api/hello.js".to_owned() };
    spec.api_in_server = Some(ApiFunctions { functions: vec![function], ..ApiFunctions::default() });
    spec.build.toolchain =
        node.and_then(Version::parse).map(|node| Toolchain { node, manager: None, bun: None, program: None });
    spec
}

/// A project's folder holding the preload, as the agent wrote it beside the build.
fn with_preload(name: &str) -> TempDir {
    let dir = TempDir::new(name);
    std::fs::create_dir_all(dir.path().join(".weft")).unwrap();
    std::fs::write(dir.path().join(FUNCTIONS_PRELOAD), "").unwrap();
    dir
}

#[test]
fn has_node_and_bun_load_the_functions_before_the_frameworks_server_and_the_apps_own_options() {
    let dir = with_preload("weft-preload");
    let mut env = BTreeMap::from([("NODE_OPTIONS".to_owned(), "--max-old-space-size=512".to_owned())]);
    add(&beside_nextjs(Some("22.11.0")), dir.path(), &mut env).unwrap();
    let preload = dir.path().join(FUNCTIONS_PRELOAD);
    let preload = preload.to_string_lossy();
    assert_eq!(env["NODE_OPTIONS"], format!("--import=\"{preload}\" --max-old-space-size=512"));
    assert_eq!(env["BUN_OPTIONS"], format!("--preload={preload}"));
}

#[test]
fn leaves_a_deploy_with_no_functions_beside_its_framework_as_it_is() {
    let dir = with_preload("weft-preload");
    let mut env = BTreeMap::new();
    let mut spec = beside_nextjs(None);
    spec.api = spec.api_in_server.take();
    add(&spec, dir.path(), &mut env).unwrap();
    add(&DeploySpec::empty(ConfigKind::Detected), dir.path(), &mut env).unwrap();
    assert!(env.is_empty(), "the function host serves them, or there are none: {env:?}");
}

#[test]
fn says_why_the_functions_are_not_loaded_and_starts_the_server_as_it_is() {
    let missing = TempDir::new("weft-preload");
    let mut env = BTreeMap::new();
    let why = add(&beside_nextjs(None), missing.path(), &mut env).unwrap_err();
    assert!(why.contains("has no .weft/preload.mjs"), "{why}");
    let dir = with_preload("weft-preload");
    for (old, new) in [("18.17.1", "18.18.0"), ("20.5.1", "20.6.0"), ("19.9.0", "21.0.0")] {
        let why = add(&beside_nextjs(Some(old)), dir.path(), &mut env).unwrap_err();
        assert!(why.contains(&format!("Node {old} cannot load")), "{why}");
        assert!(env.is_empty(), "Node {old} would refuse to start with --import: {env:?}");
        add(&beside_nextjs(Some(new)), dir.path(), &mut env).unwrap();
        env.clear();
    }
}

#[test]
fn quotes_the_preload_for_node_and_leaves_bun_out_when_its_path_has_a_space() {
    let parent = TempDir::new("weft-preload");
    let dir = parent.path().join("a \"b\"");
    std::fs::create_dir_all(dir.join(".weft")).unwrap();
    std::fs::write(dir.join(FUNCTIONS_PRELOAD), "").unwrap();
    let mut env = BTreeMap::new();
    let why = add(&beside_nextjs(None), &dir, &mut env).unwrap_err();
    assert!(why.contains("functions in api/ run on Node only"), "{why}");
    let quoted = dir.join(FUNCTIONS_PRELOAD).to_string_lossy().replace('"', "\\\"");
    assert_eq!(env["NODE_OPTIONS"], format!("--import=\"{quoted}\""));
    assert!(!env.contains_key("BUN_OPTIONS"));
}
