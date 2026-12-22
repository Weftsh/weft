use std::os::unix::fs::symlink;

use weft_domain::{
    API_HOST_COMMAND, ApiFunction, ApiFunctions, BuildOutput, ConfigKind, Service, ServiceKind,
};
use weft_testkit::TempDir;

use super::*;

/// A build whose output has a function, with a time limit, under `root` when it has one.
fn with_functions(root: Option<&str>) -> DeploySpec {
    let mut spec = DeploySpec::empty(ConfigKind::Vercel);
    spec.build.root_directory = root.map(str::to_owned);
    let time_limits = [("api/hello".to_owned(), 30)].into_iter().collect();
    spec.output =
        Some(BuildOutput { functions: vec!["api/hello".to_owned()], time_limits, ..BuildOutput::default() });
    spec
}

/// Two functions in `api/`, one of them with a time limit.
fn functions_in_api() -> ApiFunctions {
    let function = |name: &str, file: &str| ApiFunction { name: name.to_owned(), file: file.to_owned() };
    ApiFunctions {
        functions: vec![
            function("api/users/[id]", "api/users/[id].ts"),
            function("api/hello", "api/hello.js"),
        ],
        extensions: vec!["js".to_owned(), "ts".to_owned()],
        time_limits: [("api/hello".to_owned(), 5)].into_iter().collect(),
        cancels: ["api/users/[id]".to_owned()].into_iter().collect(),
        body_limits: [("api/hello".to_owned(), 9_000_000)].into_iter().collect(),
        rest_to_app: false,
    }
}

/// A deploy whose functions are in `api/`, run by the function host.
fn with_api() -> DeploySpec {
    let mut spec = DeploySpec::empty(ConfigKind::Detected);
    spec.api = Some(functions_in_api());
    spec.services.push(Service {
        name: "web".to_owned(),
        command: API_HOST_COMMAND.to_owned(),
        kind: ServiceKind::Web,
    });
    spec
}

/// A build whose web process starts through the server host.
fn with_a_server(root: Option<&str>) -> DeploySpec {
    let mut spec = DeploySpec::empty(ConfigKind::Detected);
    spec.build.root_directory = root.map(str::to_owned);
    let command = format!("node {SERVER_HOST} src/index.ts");
    spec.services.push(Service { name: "web".to_owned(), command, kind: ServiceKind::Web });
    spec
}

#[test]
fn writes_each_host_a_build_needs_in_its_root_directory() {
    let work = TempDir::new("weft-hosts");
    std::fs::create_dir_all(work.path().join("apps/web")).unwrap();
    write(&with_functions(Some("apps/web")), work.path()).unwrap();
    let dir = work.path().join("apps/web/.weft");
    assert_eq!(std::fs::read_to_string(dir.join("function-host.mjs")).unwrap(), FUNCTION_HOST_SCRIPT);
    assert_eq!(std::fs::read_to_string(dir.join("functions.mjs")).unwrap(), FUNCTIONS_SCRIPT);
    assert_eq!(std::fs::read_to_string(dir.join("function-limits.json")).unwrap(), r#"{"api/hello":30}"#);
    assert_eq!(std::fs::read_to_string(dir.join("node-helpers.mjs")).unwrap(), NODE_HELPERS_SCRIPT);
    assert_eq!(std::fs::read_to_string(dir.join("on-bun.mjs")).unwrap(), ON_BUN_SCRIPT);
    assert_eq!(std::fs::read_to_string(dir.join("answering.mjs")).unwrap(), ANSWERING_SCRIPT);
    assert_eq!(std::fs::read_to_string(dir.join("typescript-hooks.mjs")).unwrap(), TYPESCRIPT_HOOKS_SCRIPT);
    assert!(!dir.join("server-host.mjs").exists());
    write(&with_a_server(None), work.path()).unwrap();
    assert_eq!(std::fs::read_to_string(work.path().join(SERVER_HOST)).unwrap(), SERVER_HOST_SCRIPT);
    assert_eq!(std::fs::read_to_string(work.path().join(TYPESCRIPT_HOOKS)).unwrap(), TYPESCRIPT_HOOKS_SCRIPT);
    assert_eq!(
        std::fs::read_to_string(work.path().join(BESIDE)).unwrap(),
        BESIDE_SCRIPT,
        "the server host imports it"
    );
    assert!(!work.path().join(FUNCTION_HOST).exists());
    assert!(!work.path().join(FUNCTIONS_PRELOAD).exists());
}

#[test]
fn writes_the_function_host_with_the_file_and_time_limit_of_each_function_in_api() {
    let work = TempDir::new("weft-hosts");
    write(&with_api(), work.path()).unwrap();
    let read = |path: &str| std::fs::read_to_string(work.path().join(path)).unwrap();
    assert_eq!(read(FUNCTION_HOST), FUNCTION_HOST_SCRIPT);
    assert_eq!(read(API_MANIFEST), r#"{"api/hello":"api/hello.js","api/users/[id]":"api/users/[id].ts"}"#);
    assert_eq!(read(FUNCTION_LIMITS), r#"{"api/hello":5}"#);
    assert_eq!(read(FUNCTION_CANCELS), r#"["api/users/[id]"]"#);
    assert_eq!(read(BODY_LIMITS), r#"{"api/hello":9000000}"#);
    assert_eq!(read(REQUEST_BODIES), REQUEST_BODIES_SCRIPT);
    assert_eq!(read(NODE_HELPERS), NODE_HELPERS_SCRIPT);
    assert_eq!(read(TYPESCRIPT_HOOKS), TYPESCRIPT_HOOKS_SCRIPT);
    // The command the deploy runs names the manifest and the host where they are.
    assert!(API_HOST_COMMAND.contains(API_MANIFEST) && API_HOST_COMMAND.contains(FUNCTION_HOST));
}

#[test]
fn writes_the_functions_beside_a_server_where_its_host_loads_them_and_no_host_of_their_own() {
    let work = TempDir::new("weft-hosts");
    let mut spec = with_a_server(None);
    spec.api_in_server = Some(functions_in_api());
    write(&spec, work.path()).unwrap();
    let read = |path: &str| std::fs::read_to_string(work.path().join(path)).unwrap();
    assert_eq!(read(SERVER_HOST), SERVER_HOST_SCRIPT);
    assert_eq!(read(FUNCTIONS), FUNCTIONS_SCRIPT);
    assert_eq!(read(API_MANIFEST), r#"{"api/hello":"api/hello.js","api/users/[id]":"api/users/[id].ts"}"#);
    assert_eq!(read(FUNCTION_LIMITS), r#"{"api/hello":5}"#);
    assert_eq!(read(NODE_HELPERS), NODE_HELPERS_SCRIPT);
    assert!(!work.path().join(FUNCTION_HOST).exists());
    // The server host finds them beside itself, by these names, as the function host does.
    let name = |path: &str| path.rsplit('/').next().unwrap_or_default().to_owned();
    assert!(SERVER_HOST_SCRIPT.contains(&format!("'./{}'", name(FUNCTIONS))));
    assert!(SERVER_HOST_SCRIPT.contains(&format!("'{}'", name(API_MANIFEST))));
    assert!(FUNCTION_HOST_SCRIPT.contains(&format!("'./{}'", name(FUNCTIONS))));
}

#[test]
fn writes_the_preload_beside_a_frameworks_own_server_and_no_host_of_their_own() {
    let work = TempDir::new("weft-hosts");
    std::fs::create_dir_all(work.path().join("apps/web")).unwrap();
    let mut spec = DeploySpec::empty(ConfigKind::Detected);
    spec.build.root_directory = Some("apps/web".to_owned());
    spec.services.push(Service {
        name: "web".to_owned(),
        command: "npm run start".to_owned(),
        kind: ServiceKind::Web,
    });
    spec.api_in_server = Some(functions_in_api());
    write(&spec, work.path()).unwrap();
    let read = |path: &str| std::fs::read_to_string(work.path().join("apps/web").join(path)).unwrap();
    assert_eq!(read(FUNCTIONS_PRELOAD), FUNCTIONS_PRELOAD_SCRIPT);
    assert_eq!(read(BESIDE), BESIDE_SCRIPT);
    assert_eq!(read(FUNCTIONS), FUNCTIONS_SCRIPT);
    assert_eq!(read(API_MANIFEST), r#"{"api/hello":"api/hello.js","api/users/[id]":"api/users/[id].ts"}"#);
    assert_eq!(read(TYPESCRIPT_HOOKS), TYPESCRIPT_HOOKS_SCRIPT);
    assert!(!work.path().join("apps/web").join(FUNCTION_HOST).exists());
    assert!(!work.path().join("apps/web").join(SERVER_HOST).exists());
    // The preload finds them beside itself, by these names.
    let name = |path: &str| path.rsplit('/').next().unwrap_or_default().to_owned();
    for script in [FUNCTIONS_PRELOAD_SCRIPT, SERVER_HOST_SCRIPT] {
        assert!(script.contains(&format!("'./{}'", name(BESIDE))));
    }
    assert!(FUNCTIONS_PRELOAD_SCRIPT.contains(&format!("'./{}'", name(FUNCTIONS))));
    assert!(FUNCTIONS_PRELOAD_SCRIPT.contains(&format!("'{}'", name(API_MANIFEST))));
}

#[test]
fn writes_nothing_for_a_build_that_needs_no_host() {
    let work = TempDir::new("weft-hosts");
    write(&DeploySpec::empty(ConfigKind::Detected), work.path()).unwrap();
    assert!(!work.path().join(".weft").exists());
}

/// A repository, or the build it runs, can leave `.weft` (or a folder on the way to the project) as a link to anywhere
/// on the server: the agent writes nothing through it, and the build fails saying why.
#[test]
fn never_writes_a_host_through_a_link_the_repository_left() {
    for (spec, link) in [
        (with_functions(None), ".weft"),
        (with_api(), ".weft"),
        (with_a_server(None), ".weft"),
        (with_a_server(Some("apps/web")), "apps"),
        (with_functions(Some("apps/web")), "apps/web/.weft"),
    ] {
        let work = TempDir::new("weft-hosts");
        let outside = TempDir::new("weft-hosts-outside");
        std::fs::create_dir_all(outside.path().join("web/.weft")).unwrap();
        if let Some(parent) = work.path().join(link).parent() {
            std::fs::create_dir_all(parent).unwrap();
        }
        let target =
            if link == "apps" { outside.path().to_path_buf() } else { outside.path().join("web/.weft") };
        symlink(&target, work.path().join(link)).unwrap();
        let refused = write(&spec, work.path()).unwrap_err();
        assert!(refused.contains("could not write the"), "{refused}");
        let left: Vec<_> = walk(outside.path());
        assert_eq!(left, ["web", "web/.weft"], "written through {link}");
    }
}

/// Everything under `dir`, as paths relative to it, sorted.
fn walk(dir: &Path) -> Vec<String> {
    let mut found = Vec::new();
    let mut folders = vec![dir.to_path_buf()];
    while let Some(folder) = folders.pop() {
        for entry in std::fs::read_dir(&folder).unwrap() {
            let path = entry.unwrap().path();
            found.push(path.strip_prefix(dir).unwrap().to_string_lossy().into_owned());
            if path.is_dir() {
                folders.push(path);
            }
        }
    }
    found.sort();
    found
}
