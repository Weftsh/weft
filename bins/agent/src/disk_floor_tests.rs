use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime};

use serde_json::json;
use weft_adapter_fakes::MemoryRuntime;
use weft_domain::{ConfigKind, DeploySpec, FreeDisk, Service, ServiceKind};
use weft_ports::Runtime;
use weft_testkit::TempDir;

use super::*;
use crate::tests::stranded;

const HOUR: Duration = Duration::from_secs(60 * 60);
const MIB: u64 = 1 << 20;

/// A disk of 100 MiB with `percent` of its space free, and half its inodes.
fn free(percent: u64) -> Option<FreeDisk> {
    free_bytes(percent * MIB)
}

/// A disk of 100 MiB with `bytes` free, and half its inodes.
fn free_bytes(bytes: u64) -> Option<FreeDisk> {
    Some(FreeDisk { bytes_free: bytes, bytes_total: 100 * MIB, files_free: 50, files_total: 100 })
}

/// Keeps a build of `project`'s `revision` here, running one worker, kept `age` ago.
fn build(data: &Path, project: &str, revision: &str, age: Duration) {
    let builds = data.join("builds").join(project);
    std::fs::create_dir_all(builds.join(revision)).unwrap();
    std::fs::write(builds.join(revision).join("index.html"), "hello").unwrap();
    let mut spec = DeploySpec::empty(ConfigKind::Procfile);
    spec.services.push(Service {
        name: "worker".to_owned(),
        command: "python3 work.py".to_owned(),
        kind: ServiceKind::Worker,
    });
    let kept = builds.join(format!("{revision}.deploy.json"));
    std::fs::write(&kept, serde_json::to_vec(&spec).unwrap()).unwrap();
    aged(&kept, age);
    // What an agent keeps beside a build: its variables, its log, the variables of its routes and of Vercel, and the key
    // the bucket's copy is sealed under.
    for (beside, holds) in [
        ("env.json", r#"{"API_KEY":"sk_live_1"}"#),
        ("build.log", "built\n"),
        ("route-env.json", "{}"),
        ("kept", "a key"),
    ] {
        std::fs::write(builds.join(format!("{revision}.{beside}")), holds).unwrap();
    }
    std::fs::write(builds.join(format!("{revision}.vercel.json")), "{}").unwrap();
}

/// The files kept beside `project`'s `revision`, by name.
fn beside(data: &Path, project: &str, revision: &str) -> Vec<String> {
    let mut found: Vec<String> = std::fs::read_dir(data.join("builds").join(project))
        .unwrap()
        .flatten()
        .map(|file| file.file_name().to_string_lossy().into_owned())
        .filter(|name| name.strip_prefix(revision).is_some_and(|rest| rest.starts_with('.')))
        .collect();
    found.sort();
    found
}

fn aged(path: &Path, age: Duration) {
    let file = std::fs::File::options().write(true).open(path).unwrap();
    file.set_modified(SystemTime::now() - age).unwrap();
}

fn kept(data: &Path, project: &str, revision: &str) -> bool {
    let builds = data.join("builds").join(project);
    builds.join(format!("{revision}.deploy.json")).is_file() || builds.join(revision).exists()
}

/// Routes `routes` here, as the last table the control plane sent.
fn route(data: &Path, routes: &[(&str, &str)]) {
    let routes: Vec<_> = routes
        .iter()
        .map(|(project, revision)| {
            json!({"host": format!("{project}.weft.test"), "project": project, "revision": revision,
                   "environment": "production"})
        })
        .collect();
    std::fs::write(data.join("routes.json"), json!({ "routes": routes }).to_string()).unwrap();
}

#[test]
fn says_why_nothing_new_starts_only_under_the_floor_and_never_where_the_disk_cannot_be_read() {
    let data = TempDir::new("floor-refusal");
    let runtime = Arc::new(MemoryRuntime::default());
    let agent = stranded(&data, Arc::clone(&runtime)).with_disk(|_| free(5));
    let refusal = agent.floor.refusal().unwrap();
    assert!(refusal.contains("this server's disk is nearly full: 5% of its space is free"), "{refusal}");
    assert_eq!(stranded(&data, Arc::clone(&runtime)).with_disk(|_| free(40)).floor.refusal(), None);
    assert_eq!(stranded(&data, runtime).with_disk(|_| None).floor.refusal(), None);
}

#[test]
fn removes_the_oldest_build_nothing_routes_runs_or_waits_to_keep_until_the_disk_has_room() {
    let data = TempDir::new("floor-builds");
    let runtime = Arc::new(MemoryRuntime::default());
    // The disk has room once the oldest build is gone.
    let oldest = data.path().join("builds/prj_2/rev_a.deploy.json");
    let agent = stranded(&data, Arc::clone(&runtime))
        .with_disk(move |_| if oldest.exists() { free(5) } else { free(40) });
    let data = data.path();
    build(data, "prj_2", "rev_a", 3 * HOUR);
    build(data, "prj_2", "rev_b", 2 * HOUR);
    agent.look_at_disk();
    assert!(!kept(data, "prj_2", "rev_a"), "the oldest went, its folder too");
    assert_eq!(beside(data, "prj_2", "rev_a"), Vec::<String>::new(), "and its variables and log with it");
    assert!(kept(data, "prj_2", "rev_b"), "once there is room, nothing more goes");
    assert_eq!(beside(data, "prj_2", "rev_b").len(), 6);
}

#[test]
fn keeps_a_routed_build_a_running_one_a_new_one_and_one_waiting_for_the_bucket() {
    let data = TempDir::new("floor-kept");
    let runtime = Arc::new(MemoryRuntime::default());
    let agent = stranded(&data, Arc::clone(&runtime)).with_disk(|_| free(5));
    let data = data.path();
    build(data, "prj_1", "rev_1", 3 * HOUR);
    build(data, "prj_2", "rev_old", 3 * HOUR);
    build(data, "prj_2", "rev_new", Duration::from_secs(60));
    build(data, "prj_3", "rev_waits", 3 * HOUR);
    std::fs::create_dir_all(data.join("keeping/prj_3")).unwrap();
    std::fs::write(data.join("keeping/prj_3/rev_waits.json"), "{}").unwrap();
    build(data, "prj_4", "rev_runs", 3 * HOUR);
    runtime.start(&running_process("prj_4.rev_runs.worker")).unwrap();
    agent.look_at_disk();
    assert!(!kept(data, "prj_2", "rev_old"));
    assert!(kept(data, "prj_1", "rev_1"), "routed");
    assert!(kept(data, "prj_2", "rev_new"), "made less than an hour ago");
    assert!(kept(data, "prj_3", "rev_waits"), "waiting to be kept in the team's bucket");
    assert!(kept(data, "prj_4", "rev_runs"), "running");
}

/// A command copies the build it runs in, which itself may take the disk under its floor.
#[test]
fn keeps_a_build_while_a_command_runs_in_a_copy_of_it() {
    let data = TempDir::new("floor-command");
    let agent = stranded(&data, Arc::new(MemoryRuntime::default())).with_disk(|_| free(5));
    build(data.path(), "prj_2", "rev_a", 3 * HOUR);
    let (logs, log) = (&agent.apps.build_logs, data.path().join("runs/run_1.log"));
    logs.start_as(&log, "prj_2", "rev_a", "run:run_1", &std::collections::BTreeMap::new()).unwrap();
    agent.look_at_disk();
    assert!(kept(data.path(), "prj_2", "rev_a"), "a command runs");
    logs.finish_as("run:run_1");
    agent.look_at_disk();
    assert!(
        !kept(data.path(), "prj_2", "rev_a"),
        "its lines may not all be sent, but the disk is nearly full"
    );
}

fn running_process(id: &str) -> weft_ports::ProcessSpec {
    weft_ports::ProcessSpec {
        id: id.to_owned(),
        command: "serve".to_owned(),
        build: "/builds".into(),
        dir: "/builds".into(),
        env: Vec::new(),
        limits: weft_domain::AppLimits::for_environment(weft_domain::EnvTarget::Production),
        image: None,
        toolchain: Vec::new(),
        calls: None,
        service: None,
    }
}

/// Two routed apps running here, each kept two hours ago, on a disk `percent` free.
fn two_apps(data: &TempDir, runtime: &Arc<MemoryRuntime>, percent: u64) -> Agent {
    two_apps_on(data, runtime, Arc::new(AtomicU64::new(percent * MIB)))
}

/// Two routed apps running here, on a disk with what `bytes` holds free at each look, less what the agent's reserve
/// takes, as on a real disk.
fn two_apps_on(data: &TempDir, runtime: &Arc<MemoryRuntime>, bytes: Arc<AtomicU64>) -> Agent {
    let agent = stranded(data, Arc::clone(runtime)).with_disk(move |data| {
        let reserve = std::fs::metadata(data.join("disk-reserve")).map_or(0, |file| file.len());
        free_bytes(bytes.load(Ordering::SeqCst).saturating_sub(reserve))
    });
    build(data.path(), "prj_1", "rev_1", 2 * HOUR);
    build(data.path(), "prj_2", "rev_2", 2 * HOUR);
    route(data.path(), &[("prj_1", "rev_1"), ("prj_2", "rev_2")]);
    assert!(agent.run_once().is_err(), "the control plane is out of reach, and the apps run");
    assert_eq!(agent.apps.running_apps().unwrap().len(), 2);
    agent
}

fn writes(data: &TempDir, app: &str, bytes: usize) {
    let folder = data.path().join("builds").join(app);
    std::fs::write(folder.join(format!("written-{bytes}")), vec![b'x'; bytes]).unwrap();
}

#[test]
fn stops_the_running_app_whose_folder_grew_most_since_the_last_look_and_keeps_its_files() {
    let data = TempDir::new("floor-stops");
    let runtime = Arc::new(MemoryRuntime::default());
    let agent = two_apps(&data, &runtime, 5);
    writes(&data, "prj_1/rev_1", 4_000);
    agent.look_at_disk();
    assert_eq!(
        agent.apps.running_apps().unwrap().len(),
        2,
        "what was written before the first look is not judged"
    );
    writes(&data, "prj_1/rev_1", 10);
    writes(&data, "prj_2/rev_2", 1_000);
    agent.look_at_disk();
    assert!(agent.apps.is_stopped("prj_2", "rev_2"), "it grew most since the last look");
    assert_eq!(agent.apps.running_apps().unwrap().into_iter().collect::<Vec<_>>(), ["prj_1/rev_1"]);
    assert!(kept(data.path(), "prj_2", "rev_2"));
    assert!(data.path().join("builds/prj_2/rev_2/written-1000").is_file());
}

#[test]
fn stops_the_app_whose_output_grew_most_as_one_that_writes_files() {
    let data = TempDir::new("floor-prints");
    let runtime = Arc::new(MemoryRuntime::default());
    let agent = two_apps(&data, &runtime, 5);
    agent.look_at_disk();
    writes(&data, "prj_1/rev_1", 1_000);
    runtime.print("prj_2.rev_2.worker", &"tick\n".repeat(1_000));
    agent.look_at_disk();
    assert!(agent.apps.is_stopped("prj_2", "rev_2"), "what it prints is on the same disk");
    assert_eq!(agent.apps.running_apps().unwrap().into_iter().collect::<Vec<_>>(), ["prj_1/rev_1"]);
}

/// A look that could not tell what runs is no measure: taken for one, the next would find no app grown, or count the
/// whole of one's output as written since.
#[test]
fn a_look_that_cannot_tell_what_runs_leaves_the_next_to_judge_by_the_one_before() {
    let data = TempDir::new("floor-unlisted");
    let runtime = Arc::new(MemoryRuntime::default());
    let agent = two_apps(&data, &runtime, 5);
    runtime.print("prj_1.rev_1.worker", &"tick\n".repeat(10_000));
    agent.look_at_disk();
    runtime.cannot_list(Some("cannot allocate memory"));
    agent.look_at_disk();
    runtime.cannot_list(None);
    writes(&data, "prj_2/rev_2", 1_000);
    agent.look_at_disk();
    assert!(agent.apps.is_stopped("prj_2", "rev_2"), "it wrote since the last look that could tell");
    assert!(!agent.apps.is_stopped("prj_1", "rev_1"), "it has printed nothing since");
}

#[test]
fn stops_nothing_above_the_floor_nor_an_app_that_wrote_nothing() {
    let data = TempDir::new("floor-above");
    let runtime = Arc::new(MemoryRuntime::default());
    let agent = two_apps(&data, &runtime, 40);
    agent.look_at_disk();
    writes(&data, "prj_2/rev_2", 1_000);
    agent.look_at_disk();
    assert_eq!(agent.apps.running_apps().unwrap().len(), 2, "above the floor");

    let data = TempDir::new("floor-quiet");
    let agent = two_apps(&data, &runtime, 5);
    agent.look_at_disk();
    agent.look_at_disk();
    assert!(!agent.apps.is_stopped("prj_1", "rev_1") && !agent.apps.is_stopped("prj_2", "rev_2"));
}

#[test]
fn watches_what_apps_write_from_twice_the_floor_so_the_first_look_under_it_stops_the_writer() {
    let data = TempDir::new("floor-near");
    let runtime = Arc::new(MemoryRuntime::default());
    let free = Arc::new(AtomicU64::new(15 * MIB));
    let agent = two_apps_on(&data, &runtime, Arc::clone(&free));
    agent.look_at_disk();
    writes(&data, "prj_2/rev_2", 1_000);
    free.store(5 * MIB, Ordering::SeqCst);
    agent.look_at_disk();
    assert!(agent.apps.is_stopped("prj_2", "rev_2"), "it wrote since the look at 15%, under twice the floor");
    assert!(!agent.apps.is_stopped("prj_1", "rev_1"));
}

#[test]
fn lets_go_of_its_reserve_to_write_a_stop_down_and_keeps_it_again_once_the_disk_has_room() {
    let data = TempDir::new("floor-reserve");
    let runtime = Arc::new(MemoryRuntime::default());
    let free = Arc::new(AtomicU64::new(40 * MIB));
    let agent = two_apps_on(&data, &runtime, Arc::clone(&free));
    let reserve = data.path().join("disk-reserve");
    agent.look_at_disk();
    assert_eq!(
        std::fs::metadata(&reserve).map(|file| file.len()).ok(),
        Some(1 << 20),
        "kept above the floor"
    );
    free.store(15 * MIB, Ordering::SeqCst);
    agent.look_at_disk();
    writes(&data, "prj_1/rev_1", 1_000);
    free.store(5 * MIB, Ordering::SeqCst);
    agent.look_at_disk();
    assert!(agent.apps.is_stopped("prj_1", "rev_1"));
    assert!(!reserve.exists(), "let go of before the stop was written down");
    free.store(40 * MIB, Ordering::SeqCst);
    agent.look_at_disk();
    assert!(reserve.is_file(), "kept again once there is room");
}

#[test]
fn takes_its_reserve_again_only_where_that_leaves_the_disk_above_its_floor() {
    let data = TempDir::new("floor-reserve-fits");
    let runtime = Arc::new(MemoryRuntime::default());
    let free = Arc::new(AtomicU64::new(15 * MIB));
    let agent = two_apps_on(&data, &runtime, Arc::clone(&free));
    let reserve = data.path().join("disk-reserve");
    agent.look_at_disk();
    writes(&data, "prj_1/rev_1", 1_000);
    free.store(5 * MIB, Ordering::SeqCst);
    agent.look_at_disk();
    assert!(agent.apps.is_stopped("prj_1", "rev_1") && !reserve.exists());
    // The stopped app's files stay, and leave the disk over its floor by less than the reserve.
    free.store(10 * MIB + MIB / 2, Ordering::SeqCst);
    agent.look_at_disk();
    assert!(!reserve.exists(), "taking it would put the disk back under its floor");
    writes(&data, "prj_2/rev_2", 10);
    agent.look_at_disk();
    assert!(!agent.apps.is_stopped("prj_2", "rev_2"), "a line in its log is not what filled the disk");
    free.store(12 * MIB, Ordering::SeqCst);
    agent.look_at_disk();
    assert!(reserve.is_file(), "taken again once that leaves the disk above its floor");
}

#[path = "image_prune_tests.rs"]
mod image_prune_tests;
#[path = "disk_floor_unread_tests.rs"]
mod unread_tests;

#[test]
fn says_how_full_the_disk_of_its_data_folder_is_for_the_hygiene_report() {
    let dir = TempDir::new("disk-used");
    let floor = DiskFloor::parse("30").unwrap();
    let asked = dir.path().to_path_buf();
    let gauge: DiskGauge = Arc::new(move |path| if path == asked { free(16) } else { None });
    let used = FloorWatch::new(dir.path().to_path_buf(), floor, gauge).used().unwrap();
    assert_eq!(
        serde_json::to_value(used).unwrap(),
        json!({"space_used_percent": 84, "files_used_percent": 50, "keeps_free_percent": 30})
    );
    let unread = FloorWatch::new(dir.path().to_path_buf(), floor, Arc::new(|_| None));
    assert_eq!(unread.used(), None);
    let here = FloorWatch::of_this_server(dir.path().to_path_buf(), floor).used();
    assert!(here.is_some(), "statvfs reads the disk this test is on");
}
