//! What the router keeps for each revision beside its build, on a disk under its floor.

use super::*;

/// Has the router keep an answer and an image for `project`'s `revision`, last written `age` ago.
fn cached(data: &Path, project: &str, revision: &str, age: Duration) {
    for (kept, file) in [("page-cache", "0a1b"), ("image-cache", "sha256-0a1b.webp")] {
        let folder = data.join(kept).join(project).join(revision);
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join(file), "kept").unwrap();
        std::fs::File::open(&folder).unwrap().set_modified(SystemTime::now() - age).unwrap();
    }
}

/// Which of the two the router still keeps for `project`'s `revision`.
fn caches(data: &Path, project: &str, revision: &str) -> [bool; 2] {
    ["page-cache", "image-cache"].map(|kept| data.join(kept).join(project).join(revision).exists())
}

/// Two routed apps, on a disk that is short until `gone` is.
fn short_until_gone(data: &TempDir, runtime: &Arc<MemoryRuntime>, gone: &str) -> Agent {
    let gone = data.path().join(gone);
    let short = move |_: &Path| if gone.exists() { free(5) } else { free(40) };
    two_apps(data, runtime, 40).with_disk(short)
}

#[test]
fn what_the_router_kept_for_a_revision_gone_goes_before_any_build_does_or_an_app_is_stopped() {
    let data = TempDir::new("floor-caches");
    let runtime = Arc::new(MemoryRuntime::default());
    let agent = short_until_gone(&data, &runtime, "image-cache/prj_1/rev_0");
    build(data.path(), "prj_1", "rev_0", 3 * HOUR);
    agent.look_at_disk();
    writes(&data, "prj_2/rev_2", 1_000);
    cached(data.path(), "prj_1", "rev_0", HOUR);
    cached(data.path(), "prj_1", "rev_1", 2 * HOUR);
    agent.look_at_disk();
    assert_eq!(caches(data.path(), "prj_1", "rev_0"), [false, false]);
    assert_eq!(caches(data.path(), "prj_1", "rev_1"), [true, true], "routed");
    assert!(kept(data.path(), "prj_1", "rev_0"), "there was room before any build went");
    assert_eq!(agent.apps.running_apps().unwrap().len(), 2, "and no app was stopped");
}

#[test]
fn goes_the_longest_unwritten_first_while_there_is_no_room_and_never_from_under_an_app_that_runs() {
    let data = TempDir::new("floor-caches-oldest");
    let runtime = Arc::new(MemoryRuntime::default());
    let agent = short_until_gone(&data, &runtime, "image-cache/prj_3/rev_b");
    for (revision, age) in [("rev_a", 3 * HOUR), ("rev_b", 2 * HOUR), ("rev_c", HOUR), ("rev_runs", 4 * HOUR)]
    {
        cached(data.path(), "prj_3", revision, age);
    }
    runtime.start(&running_process("prj_3.rev_runs.worker")).unwrap();
    agent.look_at_disk();
    for revision in ["rev_a", "rev_b"] {
        assert_eq!(caches(data.path(), "prj_3", revision), [false, false], "{revision}");
    }
    assert_eq!(caches(data.path(), "prj_3", "rev_c"), [true, true], "once there is room, nothing more goes");
    assert_eq!(caches(data.path(), "prj_3", "rev_runs"), [true, true], "running, though no table names it");
}

#[test]
fn a_build_removed_takes_what_the_router_kept_for_it_along() {
    let data = TempDir::new("floor-caches-build");
    let data = data.path();
    for revision in ["rev_1", "rev_10"] {
        build(data, "prj_1", revision, HOUR);
        cached(data, "prj_1", revision, HOUR);
    }
    remove_build(data, "prj_1", "rev_1").unwrap();
    assert!(!kept(data, "prj_1", "rev_1"));
    assert_eq!(caches(data, "prj_1", "rev_1"), [false, false]);
    assert_eq!(caches(data, "prj_1", "rev_10"), [true, true], "another's stay");
}
