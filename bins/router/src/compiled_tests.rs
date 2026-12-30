use std::os::unix::fs::symlink;

use serde_json::json;
use weft_contracts::RouteEnvironment;
use weft_domain::ConfigKind;
use weft_testkit::TempDir;

use super::*;
use crate::state::RouterState;

/// Has the newest table name `revisions` alone, each one's deploy where the agent leaves it, and answers their routes.
fn routed<const N: usize>(data: &Path, state: &RouterState, revisions: [&str; N]) -> [HostRoute; N] {
    let builds = data.join("builds/shop");
    std::fs::create_dir_all(&builds).unwrap();
    let routes = revisions.map(|revision| {
        let spec = serde_json::to_vec(&DeploySpec::empty(ConfigKind::Vercel)).unwrap();
        std::fs::write(builds.join(format!("{revision}.deploy.json")), spec).unwrap();
        HostRoute {
            host: format!("{}.weft.test", revision.replace('_', "-")),
            project: "shop".into(),
            revision: revision.into(),
            environment: RouteEnvironment::Production,
            freeze_after_seconds: None,
            moving: None,
            spread_from: None,
            memory_mb: None,
            runs_as_production: false,
            servers: Vec::new(),
            published: Vec::new(),
        }
    });
    let table = json!({ "routes": routes.as_slice() }).to_string();
    crate::whole::write(&data.join("routes.json"), table.as_bytes()).unwrap();
    state.routes.current(&data.join("routes.json"));
    routes
}

#[test]
fn keeps_the_routes_of_no_revision_the_table_has_stopped_naming() {
    let dir = TempDir::new("compiled");
    let state = RouterState::new(dir.path());
    let compiled: Vec<_> = (1..=20)
        .map(|n| {
            let [route] = routed(dir.path(), &state, [&format!("rev_{n}")]);
            Arc::downgrade(&state.compiled(&route).unwrap())
        })
        .collect();
    let kept = compiled.iter().filter(|compiled| compiled.upgrade().is_some()).count();
    assert_eq!(kept, 1, "of twenty pushes, only the newest");
}

#[test]
fn compiles_each_revision_the_table_names_once_and_one_named_again_afresh() {
    let dir = TempDir::new("compiled-routed");
    let state = RouterState::new(dir.path());
    let [shop, preview] = routed(dir.path(), &state, ["rev_1", "rev_2"]);
    let (first, second) = (state.compiled(&shop).unwrap(), state.compiled(&preview).unwrap());
    assert!(Arc::ptr_eq(&first, &state.compiled(&shop).unwrap()), "read as another was, and kept");
    assert!(Arc::ptr_eq(&second, &state.compiled(&preview).unwrap()));
    let [pushed] = routed(dir.path(), &state, ["rev_3"]);
    state.compiled(&pushed).unwrap();
    let [back] = routed(dir.path(), &state, ["rev_1"]);
    assert!(state.compiled(&back).is_ok(), "rolled back");
}

/// The variables may be keys a route adds to a request, so a request without them is not to be sent on.
#[test]
fn compiles_no_routes_while_their_variables_cannot_be_read_and_remembers_nothing_of_it() {
    let dir = TempDir::new("compiled-unread");
    let state = RouterState::new(dir.path());
    let [shop, preview] = routed(dir.path(), &state, ["rev_1", "rev_2"]);
    let before = state.compiled(&preview).unwrap();
    // A link that points to itself: there, and no read of it works, for root neither.
    let kept =
        ["rev_1", "rev_2"].map(|revision| dir.path().join(format!("builds/shop/{revision}.route-env.json")));
    for path in &kept {
        symlink(path, path).unwrap();
    }
    let reason = state.compiled(&shop).unwrap_err();
    assert!(reason.starts_with(&format!("cannot read {}: ", kept[0].display())), "{reason}");
    assert!(Arc::ptr_eq(&before, &state.compiled(&preview).unwrap()), "compiled before, and served on");
    std::fs::remove_file(&kept[0]).unwrap();
    std::fs::write(&kept[0], "{}").unwrap();
    assert!(state.compiled(&shop).is_ok(), "read again at the next request");
}
