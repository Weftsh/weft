use std::io::Read;

use weft_testkit::{TempDir, time_that_ran::Limit};

use super::*;

#[path = "runtime_unread_tests.rs"]
mod unread;

fn runtime() -> (ProcessRuntime, TempDir) {
    let dir = TempDir::new("process-runtime");
    (ProcessRuntime::new(dir.path().join("run")).unwrap(), dir)
}

fn spec(id: &str, command: &str, dir: &TempDir) -> ProcessSpec {
    ProcessSpec {
        id: id.to_owned(),
        command: command.to_owned(),
        build: dir.path().to_path_buf(),
        dir: dir.path().to_path_buf(),
        env: vec![("GREETING".to_owned(), "hello".to_owned())],
        limits: weft_domain::AppLimits::for_environment(weft_domain::EnvTarget::Preview),
        image: None,
        toolchain: Vec::new(),
        calls: None,
        service: None,
    }
}

/// Waits for `condition`, failing after five seconds.
fn eventually(mut condition: impl FnMut() -> bool) {
    let limit = Limit::of(Duration::from_secs(5));
    while !condition() {
        assert!(!limit.is_over(), "never happened");
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn exited(runtime: &ProcessRuntime, id: &str) -> Option<(Option<i32>, String)> {
    runtime.processes().unwrap().into_iter().find(|(found, _)| found == id).and_then(|(_, status)| {
        match status {
            ProcessStatus::Exited { code, output_tail } => Some((code, output_tail)),
            ProcessStatus::Running => None,
        }
    })
}

/// Whether a process with this runtime's mark for `id` is alive anywhere.
fn alive(id: &str) -> bool {
    std::fs::read_dir("/proc").unwrap().flatten().any(|entry| {
        entry.file_name().to_str().and_then(|n| n.parse::<u32>().ok()).is_some_and(|pid| ours(pid, id))
    })
}

/// Starts `sh` on `command` and waits until its environment can be read: for a moment around an `exec`, the first one
/// too, it is empty and the process counts as nobody's. A `command` whose shell stays (no `exec`, and not `sleep` as its
/// last word, which some shells `exec` by themselves) is counted from then on.
fn start_counted(runtime: &ProcessRuntime, spec: &ProcessSpec) {
    runtime.start(spec).unwrap();
    eventually(|| runtime.usage(&spec.id).is_some());
}

weft_testkit::runtime_contract!(runtime());

#[test]
fn runs_an_app_on_the_toolchain_its_build_ran_on() {
    let (runtime, dir) = runtime();
    let node = crate::tests::toolchain("v20.18.1");
    let app =
        ProcessSpec { toolchain: vec![node.path().to_path_buf()], ..spec("p.r.node", "node; exit 4", &dir) };
    runtime.start(&app).unwrap();
    eventually(|| exited(&runtime, "p.r.node").is_some());
    assert_eq!(exited(&runtime, "p.r.node"), Some((Some(4), "v20.18.1".to_owned())));
}

#[test]
fn reports_a_process_that_exits_with_its_code_and_the_end_of_its_output() {
    let (runtime, dir) = runtime();
    runtime
        .start(&spec("p.r.web", "echo starting; echo 'Error: PORT is not set' >&2; exit 3", &dir))
        .unwrap();
    eventually(|| exited(&runtime, "p.r.web").is_some());
    let (code, output) = exited(&runtime, "p.r.web").unwrap();
    assert_eq!(code, Some(3));
    assert_eq!(output, "starting\nError: PORT is not set");
}

#[test]
fn runs_in_its_directory_with_only_its_own_environment() {
    // Cargo and nextest run tests with CARGO_MANIFEST_DIR set: the runtime must not hand it on, as it must
    // not hand on the agent's token.
    assert!(std::env::var_os("CARGO_MANIFEST_DIR").is_some());
    let (runtime, dir) = runtime();
    let command = "echo \"$GREETING ${CARGO_MANIFEST_DIR:-unset}\" > seen.txt; pwd >> seen.txt";
    runtime.start(&spec("p.r.web", command, &dir)).unwrap();
    eventually(|| exited(&runtime, "p.r.web").is_some());
    let seen = std::fs::read_to_string(dir.path().join("seen.txt")).unwrap();
    let mut lines = seen.lines();
    assert_eq!(lines.next(), Some("hello unset"));
    assert_eq!(lines.next().map(std::path::Path::new), Some(dir.path().canonicalize().unwrap().as_path()));
}

#[test]
fn shows_the_output_of_a_process_that_is_still_running() {
    let (runtime, dir) = runtime();
    runtime.start(&spec("p.r.web", "echo 'listening soon'; sleep 60", &dir)).unwrap();
    eventually(|| runtime.output_tail("p.r.web") == "listening soon");
    runtime.stop("p.r.web").unwrap();
    assert_eq!(runtime.output_tail("p.r.web"), "");
}

#[test]
fn reads_new_output_line_by_line_and_starts_over_after_a_restart() {
    let (runtime, dir) = runtime();
    runtime.start(&spec("p.r.web", "echo one; echo two; printf 'half'; sleep 60", &dir)).unwrap();
    eventually(|| runtime.output_tail("p.r.web").ends_with("half"));
    let (first, next) = runtime.read_output("p.r.web", 0);
    assert_eq!(first, "one\ntwo\n", "a line still being written waits for the next read");
    assert_eq!(runtime.read_output("p.r.web", next), (String::new(), next));
    runtime.stop("p.r.web").unwrap();
    runtime.start(&spec("p.r.web", "echo again; sleep 60", &dir)).unwrap();
    eventually(|| runtime.output_tail("p.r.web") == "again");
    assert_eq!(runtime.read_output("p.r.web", next).0, "again\n", "a new output starts at its beginning");
    runtime.stop("p.r.web").unwrap();
}

#[test]
fn starts_again_a_process_that_exited() {
    let (runtime, dir) = runtime();
    runtime.start(&spec("p.r.web", "exit 1", &dir)).unwrap();
    eventually(|| exited(&runtime, "p.r.web").is_some());
    runtime.start(&spec("p.r.web", "sleep 60", &dir)).unwrap();
    assert_eq!(runtime.processes().unwrap(), [("p.r.web".to_owned(), ProcessStatus::Running)]);
}

#[test]
fn stops_everything_a_process_started() {
    let (runtime, dir) = runtime();
    runtime.start(&spec("p.r.web", "sleep 60 & sleep 60 & wait", &dir)).unwrap();
    eventually(|| alive("p.r.web"));
    runtime.stop("p.r.web").unwrap();
    eventually(|| !alive("p.r.web"));
}

/// What is kept in the runtime's folder.
fn kept(dir: &TempDir) -> Vec<String> {
    let files = std::fs::read_dir(dir.path().join("run")).unwrap().flatten();
    let mut names: Vec<String> = files.map(|file| file.file_name().into_string().unwrap()).collect();
    names.sort();
    names
}

#[test]
fn keeps_nothing_of_a_process_once_it_is_stopped_nor_of_one_no_runtime_took_over() {
    let (first, dir) = runtime();
    for id in ["p.r.stopped", "p.r.kept", "p.r.gone"] {
        first.start(&spec(id, "echo up; sleep 60; :", &dir)).unwrap();
    }
    eventually(|| first.output_tail("p.r.stopped") == "up" && first.output_tail("p.r.kept") == "up");
    first.stop("p.r.stopped").unwrap();
    assert_eq!(kept(&dir), ["p.r.gone.log", "p.r.gone.pid", "p.r.kept.log", "p.r.kept.pid"]);
    // One ends while no agent runs, and one left its output here before outputs went with their process.
    let gone: u32 = recorded(&dir, "p.r.gone").parse().unwrap();
    first.hand_over();
    signal_group(gone, Signal::KILL);
    eventually(|| !ours(gone, "p.r.gone"));
    drop(first);
    std::fs::write(dir.path().join("run/p.r.older.log"), "left").unwrap();
    let next = ProcessRuntime::new(dir.path().join("run")).unwrap();
    assert_eq!(kept(&dir), ["p.r.kept.log", "p.r.kept.pid"], "only what runs is kept");
    assert_eq!(next.output_tail("p.r.kept"), "up", "with what it printed for the agent before");
}

#[test]
fn stops_its_processes_when_dropped() {
    let (runtime, dir) = runtime();
    runtime.start(&spec("p.r.drop", "sleep 60", &dir)).unwrap();
    eventually(|| alive("p.r.drop"));
    drop(runtime);
    eventually(|| !alive("p.r.drop"));
}

/// The process group a runtime in `dir` recorded for `id`.
fn recorded(dir: &TempDir, id: &str) -> String {
    let text = std::fs::read_to_string(dir.path().join(format!("run/{id}.pid"))).unwrap();
    text.lines().next().unwrap_or_default().to_owned()
}

#[test]
fn hands_its_processes_over_to_the_next_runtime_which_keeps_the_same_ones() {
    let (first, dir) = runtime();
    let web = spec("p.r.handed", "sleep 60; :", &dir);
    first.start(&web).unwrap();
    eventually(|| alive("p.r.handed"));
    let group = recorded(&dir, "p.r.handed");
    // An agent stopping for an upgrade leaves its apps serving.
    first.hand_over();
    drop(first);
    assert!(alive("p.r.handed"), "a process handed over outlives its runtime");
    let second = ProcessRuntime::new(dir.path().join("run")).unwrap();
    assert_eq!(second.processes().unwrap(), [("p.r.handed".to_owned(), ProcessStatus::Running)]);
    second.start(&web).unwrap();
    assert_eq!(recorded(&dir, "p.r.handed"), group, "the same process, not a new one");
    second.stop("p.r.handed").unwrap();
    eventually(|| !alive("p.r.handed"));
}

#[test]
fn replaces_a_process_it_took_over_when_asked_to_start_it_differently() {
    let (first, dir) = runtime();
    first.start(&spec("p.r.replaced", "sleep 60; :", &dir)).unwrap();
    eventually(|| alive("p.r.replaced"));
    let group = recorded(&dir, "p.r.replaced");
    first.hand_over();
    drop(first);
    let second = ProcessRuntime::new(dir.path().join("run")).unwrap();
    second.start(&spec("p.r.replaced", "sleep 61; :", &dir)).unwrap();
    assert_ne!(recorded(&dir, "p.r.replaced"), group);
    // Stopped: a zombie here, since the earlier "agent" is this test, but no longer running as ours.
    let old: u32 = group.parse().unwrap();
    eventually(|| !ours(old, "p.r.replaced"));
    drop(second);
    eventually(|| !alive("p.r.replaced"));
}

#[test]
fn takes_over_the_processes_of_a_runtime_that_died_and_stops_them_when_dropped() {
    let (first, dir) = runtime();
    first.start(&spec("p.r.left", "sleep 60; :", &dir)).unwrap();
    eventually(|| alive("p.r.left"));
    // An agent killed outright never runs its destructor: its apps keep serving for the next one.
    std::mem::forget(first);
    let second = ProcessRuntime::new(dir.path().join("run")).unwrap();
    assert!(alive("p.r.left"));
    assert_eq!(second.processes().unwrap(), [("p.r.left".to_owned(), ProcessStatus::Running)]);
    drop(second);
    eventually(|| !alive("p.r.left"));
}

#[test]
fn never_stops_a_stranger_that_took_a_recorded_pid() {
    let (_runtime, dir) = runtime();
    let mut stranger = Command::new("sh");
    stranger.args(["-c", "echo; read _"]).stdin(Stdio::piped()).stdout(Stdio::piped()).process_group(0);
    let mut stranger = stranger.spawn().unwrap();
    // Once it has said that it runs: until then its environment is empty, and no mark is compared.
    stranger.stdout.as_mut().unwrap().read_exact(&mut [0]).unwrap();
    std::fs::write(dir.path().join("run/p.r.web.pid"), stranger.id().to_string()).unwrap();
    let _next = ProcessRuntime::new(dir.path().join("run")).unwrap();
    // `wait` closes its stdin, so `read` fails and it ends by itself; one that was killed has no exit code.
    assert_eq!(stranger.wait().unwrap().code(), Some(1), "the stranger was killed");
}

#[test]
fn reads_what_a_running_process_and_its_children_have_used() {
    let (runtime, dir) = runtime();
    let busy = "i=0; while [ $i -lt 100000 ]; do i=$((i+1)); done; echo done; sleep 60 & wait";
    runtime.start(&spec("prj_1.rev_1.used", busy, &dir)).unwrap();
    eventually(|| runtime.read_output("prj_1.rev_1.used", 0).0 == "done\n");
    let used = runtime.usage("prj_1.rev_1.used").expect("its processes can be read");
    assert!(used.cpu_ms > 0 && used.memory_mb > 0, "{used:?}");
    runtime.stop("prj_1.rev_1.used").unwrap();
    assert_eq!(runtime.usage("prj_1.rev_1.used"), None);
}

/// The test stack and a developer's machine: a spread runs one deployment, so one id, on two agents side by side.
#[test]
fn tells_only_its_own_processes_from_those_another_runtime_runs_under_the_same_id() {
    let ((busy, busy_dir), (quiet, quiet_dir)) = (runtime(), runtime());
    start_counted(&busy, &spec("p.r.spread", "while :; do :; done", &busy_dir));
    start_counted(&quiet, &spec("p.r.spread", "sleep 60; :", &quiet_dir));
    // CPU time only grows while the loop runs, however slowly on a busy machine: a wait with no limit of its own.
    while busy.usage("p.r.spread").expect("its own process is counted").cpu_ms <= 1_000 {
        assert_eq!(exited(&busy, "p.r.spread"), None);
        std::thread::sleep(Duration::from_millis(20));
    }
    let used = quiet.usage("p.r.spread").expect("its own process is counted");
    assert!(used.cpu_ms < 200, "it only sleeps: {used:?}");
}

#[test]
fn still_counts_what_left_the_process_group() {
    let (runtime, dir) = runtime();
    // The shell that did the work stays: during an `exec` its environment cannot be read, and it would not be counted.
    let left = "echo $$; i=0; while [ $i -lt 100000 ]; do i=$((i+1)); done; echo done; sleep 60; :";
    runtime.start(&spec("p.r.left-group", &format!("setsid sh -c '{left}' & wait"), &dir)).unwrap();
    eventually(|| runtime.read_output("p.r.left-group", 0).0.ends_with("done\n"));
    let output = runtime.read_output("p.r.left-group", 0).0;
    let child: u32 = output.lines().next().unwrap().parse().unwrap();
    let group = runtime.pids("p.r.left-group").unwrap();
    let (all, in_group) = (runtime.usage("p.r.left-group"), crate::usage::of(group.iter().copied()));
    // In a session of its own, so stopping the app does not reach it.
    signal_group(child, Signal::KILL);
    assert!(!group.contains(&child), "{child} is still in the group {group:?}");
    let (all, in_group) = (all.unwrap(), in_group.unwrap());
    assert!(all.cpu_ms > in_group.cpu_ms, "{all:?} with it, {in_group:?} without");
}

#[test]
fn takes_over_and_counts_a_process_of_an_agent_that_did_not_name_its_folder() {
    let dir = TempDir::new("process-runtime");
    let run = dir.path().join("run");
    std::fs::create_dir_all(&run).unwrap();
    let web = spec("p.r.before", "sleep 60", &dir);
    let mut before = Command::new("sleep");
    before.arg("60").env_clear().envs(crate::passed_through()).env(MARK, &web.id).process_group(0);
    let mut before = before.spawn().unwrap();
    eventually(|| ours(before.id(), &web.id));
    std::fs::write(run.join("p.r.before.pid"), format!("{}\n{}\n", before.id(), fingerprint(&web))).unwrap();
    let next = ProcessRuntime::new(run).unwrap();
    let (found, used) = (next.processes().unwrap(), next.usage("p.r.before"));
    before.kill().unwrap();
    before.wait().unwrap();
    assert_eq!(found, [("p.r.before".to_owned(), ProcessStatus::Running)]);
    assert!(used.is_some_and(|used| used.memory_mb > 0), "{used:?}");
}

#[test]
fn counts_what_it_takes_over_however_its_folder_was_given() {
    let dir = TempDir::new("process-runtime");
    let run = dir.path().join("run");
    std::fs::create_dir_all(&run).unwrap();
    let link = dir.path().join("link");
    std::os::unix::fs::symlink(&run, &link).unwrap();
    // Up from where this test runs to the root, then down to the folder.
    let up = std::env::current_dir().unwrap().components().skip(1).map(|_| "..").collect::<PathBuf>();
    let relative = up.join(run.strip_prefix("/").unwrap());
    assert!(relative.is_relative() && relative.is_dir(), "{relative:?}");

    let first = ProcessRuntime::new(&link).unwrap();
    start_counted(&first, &spec("p.r.again", "sleep 60; :", &dir));
    first.hand_over();
    drop(first);
    for given in [&relative, &run, &link] {
        let next = ProcessRuntime::new(given).unwrap();
        let used = next.usage("p.r.again");
        assert!(used.is_some_and(|used| used.memory_mb > 0), "given as {given:?}: {used:?}");
        next.hand_over();
    }
    drop(ProcessRuntime::new(&run).unwrap());
}

#[test]
fn refuses_a_dockerfile_image_instead_of_running_its_entrypoint_on_the_host() {
    use weft_domain::ImageConfig;
    use weft_ports::ImageProcess;
    let (runtime, dir) = runtime();
    let rootfs = dir.path().join("rootfs");
    std::fs::create_dir_all(&rootfs).unwrap();
    let image = ProcessSpec {
        image: Some(ImageProcess { rootfs, config: ImageConfig::default(), port: 20_001 }),
        command: "docker-entrypoint.sh npm start".to_owned(),
        ..spec("prj.rev.web", "docker-entrypoint.sh npm start", &dir)
    };
    let err = runtime.start(&image).unwrap_err();
    let said = err.to_string();
    assert!(said.contains("Dockerfile image"), "{said}");
    assert!(said.contains("decision 0207"), "{said}");
    assert!(!said.contains("not found"), "must refuse before spawning sh -c");
}

/// A service's image runs as a container or not at all, and whoever runs the server is told what to change.
#[test]
fn refuses_a_service_and_a_command_in_one_and_says_what_the_server_lacks() {
    let (runtime, dir) = runtime();
    let service = weft_testkit::runtime::service("svc_1", dir.path());
    let why = runtime.runs_services().unwrap_err();
    assert!(why.contains("containers") && why.contains("WEFT_RUNTIME"), "{why}");
    let started = runtime.start(&service).unwrap_err().to_string();
    assert_eq!(started, format!("could not start `svc_1`: {why}"));
    assert_eq!(runtime.processes().unwrap(), []);
    let ran = runtime.run_in("svc_1", &["true".to_owned()], Duration::from_secs(1)).unwrap_err().to_string();
    assert_eq!(ran, format!("could not run a command in `svc_1`: {why}"));
}

#[test]
fn says_which_processes_an_app_runs_as_its_own_and_what_it_started() {
    let (runtime, dir) = runtime();
    runtime.start(&spec("p.r.pids", "sleep 60 & echo $! > half; mv half child.txt; wait", &dir)).unwrap();
    eventually(|| dir.path().join("child.txt").exists());
    let child: u32 = std::fs::read_to_string(dir.path().join("child.txt")).unwrap().trim().parse().unwrap();
    let shell = runtime.table().get("p.r.pids").map(Child::id).unwrap();
    let pids = runtime.pids("p.r.pids").unwrap();
    assert!(pids.contains(&shell) && pids.contains(&child), "{pids:?} lacks the shell {shell} or {child}");
    assert!(!pids.contains(&std::process::id()), "the agent is not the app");
    assert_eq!(runtime.pids("p.r.unknown"), None);
    runtime.stop("p.r.pids").unwrap();
    assert_eq!(runtime.pids("p.r.pids"), None, "a stopped process runs as nothing");
}
