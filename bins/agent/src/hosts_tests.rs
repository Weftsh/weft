use std::os::unix::fs::symlink;

use weft_domain::{BuildOutput, ConfigKind, Service, ServiceKind};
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
    assert_eq!(std::fs::read_to_string(dir.join("function-limits.json")).unwrap(), r#"{"api/hello":30}"#);
    assert!(!dir.join("server-host.mjs").exists());
    write(&with_a_server(None), work.path()).unwrap();
    assert_eq!(std::fs::read_to_string(work.path().join(SERVER_HOST)).unwrap(), SERVER_HOST_SCRIPT);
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
