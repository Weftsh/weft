//! An app of which the system could not read a part at one look (decision 0185): no measure of what it wrote.

use std::os::unix::fs::PermissionsExt;

use super::*;

/// Under the floor, one look at which something of `prj_1` `cannot` be read, between looks that work.
#[track_caller]
fn is_no_growth_after_a_look_that_failed(name: &str, cannot: impl Fn(&Path, &MemoryRuntime, bool)) {
    let data = TempDir::new(name);
    let runtime = Arc::new(MemoryRuntime::default());
    let agent = two_apps(&data, &runtime, 5);
    writes(&data, "prj_1/rev_1", 1_000);
    runtime.print("prj_1.rev_1.worker", "ready");
    agent.look_at_disk();
    cannot(data.path(), &runtime, true);
    agent.look_at_disk();
    cannot(data.path(), &runtime, false);
    agent.look_at_disk();
    assert_eq!(agent.apps.running_apps().unwrap().len(), 2, "neither wrote anything");
    writes(&data, "prj_1/rev_1", 10);
    agent.look_at_disk();
    assert!(agent.apps.is_stopped("prj_1", "rev_1"), "it is judged again");
}

/// Near the floor or under it, `prj_1` writes much while it `cannot` be read, and `prj_2` a little after: under the floor
/// it is the one to stop.
#[track_caller]
fn is_judged_from_its_last_good_look(
    name: &str,
    failed_at: u64,
    cannot: impl Fn(&Path, &MemoryRuntime, bool),
    fills: impl Fn(&TempDir, &MemoryRuntime),
) {
    let data = TempDir::new(name);
    let runtime = Arc::new(MemoryRuntime::default());
    let free = Arc::new(AtomicU64::new(failed_at * MIB));
    let agent = two_apps_on(&data, &runtime, Arc::clone(&free));
    agent.look_at_disk();
    // Near the floor it measures every ten seconds, which are over.
    agent.floor.before.lock().unwrap().at = None;
    cannot(data.path(), &runtime, true);
    fills(&data, &runtime);
    agent.look_at_disk();
    assert_eq!(agent.apps.running_apps().unwrap().len(), 2, "the other wrote nothing");
    cannot(data.path(), &runtime, false);
    free.store(5 * MIB, Ordering::SeqCst);
    writes(&data, "prj_2/rev_2", 10);
    agent.look_at_disk();
    assert!(agent.apps.is_stopped("prj_1", "rev_1"), "it wrote most since it was last measured");
    assert!(!agent.apps.is_stopped("prj_2", "rev_2"), "it is not stopped in the other's place");
}

/// Puts a file where the folder of `prj_1` is, and the folder back.
fn no_folder(data: &Path, _: &MemoryRuntime, cannot: bool) {
    let (there, away) = (data.join("builds/prj_1/rev_1"), data.join("away"));
    if cannot {
        std::fs::rename(&there, &away).unwrap();
        std::fs::write(&there, "no folder").unwrap();
    } else {
        std::fs::remove_file(&there).unwrap();
        std::fs::rename(&away, &there).unwrap();
    }
}

fn no_output(_: &Path, runtime: &MemoryRuntime, cannot: bool) {
    runtime.cannot_size_output(cannot.then_some("prj_1.rev_1.worker"));
}

#[test]
fn a_folder_that_could_not_be_opened_at_one_look_is_no_growth_at_the_next() {
    is_no_growth_after_a_look_that_failed("floor-unread-folder", no_folder);
}

#[test]
fn output_that_could_not_be_sized_at_one_look_is_no_growth_at_the_next() {
    is_no_growth_after_a_look_that_failed("floor-unread-output", no_output);
}

#[test]
fn what_an_app_wrote_while_it_could_not_be_read_counts_once_it_can_and_no_other_is_stopped_for_it() {
    for (failed_at, when) in [(5, "under"), (15, "near")] {
        is_judged_from_its_last_good_look(
            &format!("floor-filled-{when}"),
            failed_at,
            no_folder,
            |data, _| {
                std::fs::write(data.path().join("away/much"), vec![b'x'; 5_000]).unwrap();
            },
        );
        is_judged_from_its_last_good_look(
            &format!("floor-printed-{when}"),
            failed_at,
            no_output,
            |_, runtime| {
                runtime.print("prj_1.rev_1.worker", &"tick\n".repeat(1_000));
            },
        );
    }
}

#[test]
fn an_app_that_closes_its_folder_to_the_agent_stays_measured_and_one_with_no_folder_counts_as_nothing() {
    let data = TempDir::new("floor-closed");
    build(data.path(), "prj_1", "rev_1", HOUR);
    let (builds, folder) = (data.path().join("builds/prj_1"), data.path().join("builds/prj_1/rev_1"));
    let mode = |mode| std::fs::set_permissions(&folder, PermissionsExt::from_mode(mode)).unwrap();
    mode(0o000);
    assert!(written(&builds, "rev_1").unwrap().is_some());
    mode(0o700);
    std::fs::remove_dir_all(&folder).unwrap();
    assert_eq!(written(&builds, "rev_1").unwrap(), Some(Written::default()));
}
