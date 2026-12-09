//! The runtime service gives a container only a build and toolchain of the agent's user's, as it found them, and
//! answers only that user. Each attack the agent's user could try is tried here: these make real containers and
//! mounts, so they run as root, as the crate's other tests do.

use std::os::unix::fs::symlink;
use std::sync::atomic::{AtomicU32, Ordering};

use weft_domain::{AppLimits, EnvTarget};
use weft_ports::ProcessSpec;
use weft_testkit::TempDir;

use super::*;
use crate::ServiceRuntime;

/// The agent's user in these tests: the folders it is given are this user's.
const AGENT: u32 = 65534;

/// A service for an agent whose data folder is `<dir>/data`, its own folder `<dir>/home`, its containers'
/// cgroups under one of their own.
struct Fixture {
    service: Option<Arc<RuntimeService>>,
    cgroups: String,
    dir: TempDir,
}

impl Fixture {
    fn new(uid: u32) -> Self {
        static COUNT: AtomicU32 = AtomicU32::new(0);
        let cgroups =
            format!("/weft-tests/service-{}-{}", std::process::id(), COUNT.fetch_add(1, Ordering::SeqCst));
        let dir = TempDir::new("runtime-service");
        let data = dir.path().join("data");
        std::fs::create_dir_all(data.join("builds")).unwrap();
        std::fs::create_dir_all(data.join("toolchains")).unwrap();
        let allowed = Allowed { data, uid };
        let service = RuntimeService::serving(&dir.path().join("home"), &cgroups, allowed).unwrap();
        Self { service: Some(Arc::new(service)), cgroups, dir }
    }

    fn service(&self) -> &RuntimeService {
        self.service.as_ref().unwrap()
    }

    fn data(&self) -> PathBuf {
        self.dir.path().join("data")
    }

    /// A build as the agent keeps them, the agent's user's, with one file in it.
    fn build(&self, project: &str, revision: &str, said: &str) -> PathBuf {
        let build = self.data().join("builds").join(project).join(revision);
        std::fs::create_dir_all(&build).unwrap();
        std::fs::write(build.join("said"), said).unwrap();
        for path in [build.parent().unwrap(), &build, &build.join("said")] {
            std::os::unix::fs::chown(path, Some(AGENT), Some(AGENT)).unwrap();
        }
        build
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        if let Some(service) = self.service.take() {
            for (id, _) in service.runtime.processes() {
                drop(service.handle(Request::Stop(id)));
            }
        }
        let parent = self.cgroups.trim_start_matches('/');
        for hierarchy in std::fs::read_dir("/sys/fs/cgroup").into_iter().flatten().flatten() {
            drop(std::fs::remove_dir(hierarchy.path().join(parent)));
        }
        drop(std::fs::remove_dir(Path::new("/sys/fs/cgroup").join(parent)));
    }
}

fn spec(id: &str, command: &str, build: &Path) -> Spec {
    let process = ProcessSpec {
        id: id.to_owned(),
        command: command.to_owned(),
        build: build.to_path_buf(),
        dir: build.to_path_buf(),
        env: Vec::new(),
        limits: AppLimits::for_environment(EnvTarget::Preview),
        image: None,
        toolchain: Vec::new(),
    };
    Spec::of(&process).unwrap()
}

/// What the process `id` printed, once it has exited.
fn printed(service: &RuntimeService, id: &str) -> String {
    let started = std::time::Instant::now();
    loop {
        let exited =
            service.runtime.processes().iter().any(|(each, status)| {
                each == id && matches!(status, weft_ports::ProcessStatus::Exited { .. })
            });
        if exited {
            return service.runtime.read_output(id, 0).0;
        }
        assert!(started.elapsed() < Duration::from_secs(10), "{id} never exited");
        std::thread::sleep(Duration::from_millis(50));
    }
}

fn refused(answer: Answer, saying: &str) {
    match answer {
        Answer::Failed(why) => assert!(why.contains(saying), "refused for another reason: {why}"),
        other => panic!("not refused: {other:?}"),
    }
}

#[test]
fn takes_only_process_ids_the_agent_makes() {
    for id in ["prj_1.rev_1.web", "prj_1.rev_1.web-2", "weft-check", "a"] {
        assert_eq!(process_id(id), Ok(()), "{id}");
    }
    let long = "a".repeat(201);
    for id in ["", "..", "../x", "a/b", "/etc", ".hidden", "-flag", "a..b", "a b", "a\nb", "a\0b", "é", &long]
    {
        assert!(process_id(id).is_err(), "took {id:?}");
    }
}

#[test]
fn runs_a_build_of_the_agents_user_as_that_user() {
    let fixture = Fixture::new(AGENT);
    let build = fixture.build("prj_1", "rev_1", "from the build\n");
    let answer = fixture.service().handle(Request::Start(spec("prj_1.rev_1.web", "id -u; cat said", &build)));
    assert_eq!(answer, Answer::Done);
    assert_eq!(printed(fixture.service(), "prj_1.rev_1.web"), format!("{AGENT}\nfrom the build\n"));
}

#[test]
fn refuses_a_process_id_that_names_a_path_before_touching_anything() {
    let fixture = Fixture::new(AGENT);
    let home = fixture.dir.path().join("home");
    let victim = home.join("victim");
    std::fs::create_dir_all(&victim).unwrap();
    std::fs::write(victim.join("kept"), "kept").unwrap();
    for id in ["../victim", "../../victim", "../../home/victim", "/etc"] {
        refused(fixture.service().handle(Request::Stop(id.to_owned())), "is not a process id");
        refused(fixture.service().handle(Request::ForgetSnapshot(id.to_owned())), "is not a process id");
        refused(fixture.service().handle(Request::Checkpoint(id.to_owned())), "is not a process id");
        refused(fixture.service().handle(Request::OutputTail(id.to_owned())), "is not a process id");
    }
    assert_eq!(std::fs::read_to_string(victim.join("kept")).unwrap(), "kept");
}

#[test]
fn refuses_a_build_reached_through_a_link() {
    let fixture = Fixture::new(AGENT);
    let real = fixture.build("prj_real", "rev_1", "real");
    let builds = fixture.data().join("builds");
    // The project's folder a link, then the build itself a link, then a link to a folder outside the data.
    symlink(real.parent().unwrap(), builds.join("prj_link")).unwrap();
    std::fs::create_dir_all(builds.join("prj_2")).unwrap();
    symlink(&real, builds.join("prj_2/rev_link")).unwrap();
    symlink("/etc", builds.join("prj_2/rev_etc")).unwrap();
    for build in [builds.join("prj_link/rev_1"), builds.join("prj_2/rev_link"), builds.join("prj_2/rev_etc")]
    {
        let answer = fixture.service().handle(Request::Start(spec("prj_2.rev_1.web", "true", &build)));
        refused(answer, "with no link on the way");
    }
    assert!(fixture.service().runtime.processes().is_empty());
}

#[test]
fn refuses_a_build_outside_the_agents_builds() {
    let fixture = Fixture::new(AGENT);
    let build = fixture.build("prj_1", "rev_1", "real");
    let outside = fixture.data().join("other/prj_1/rev_1");
    std::fs::create_dir_all(&outside).unwrap();
    std::os::unix::fs::chown(&outside, Some(AGENT), Some(AGENT)).unwrap();
    let dotted = fixture.data().join("builds/prj_1/rev_1/../../../other/prj_1/rev_1");
    let shallow = fixture.data().join("builds/prj_1");
    let deep = build.join("deeper");
    std::fs::create_dir_all(&deep).unwrap();
    for build in
        [outside, dotted, shallow, deep, PathBuf::from("/etc"), PathBuf::from("relative/prj_1/rev_1")]
    {
        let answer = fixture.service().handle(Request::Start(spec("prj_1.rev_1.web", "true", &build)));
        refused(answer, "is not a folder of");
    }
}

#[test]
fn refuses_a_build_that_is_not_the_agents_users() {
    let fixture = Fixture::new(AGENT);
    let build = fixture.build("prj_1", "rev_1", "real");
    std::os::unix::fs::chown(&build, Some(0), Some(0)).unwrap();
    let answer = fixture.service().handle(Request::Start(spec("prj_1.rev_1.web", "true", &build)));
    refused(answer, "is not the agent's user's");
    std::os::unix::fs::chown(&build, Some(1000), Some(1000)).unwrap();
    let answer = fixture.service().handle(Request::Start(spec("prj_1.rev_1.web", "true", &build)));
    refused(answer, "is not the agent's user's");
}

#[test]
fn refuses_a_folder_to_run_in_outside_the_build() {
    let fixture = Fixture::new(AGENT);
    let build = fixture.build("prj_1", "rev_1", "real");
    for dir in [fixture.data(), build.join("../rev_2"), PathBuf::from("/")] {
        let mut asked = spec("prj_1.rev_1.web", "true", &build);
        asked.dir = dir;
        refused(fixture.service().handle(Request::Start(asked)), "is not a folder of its build");
    }
}

#[test]
fn refuses_a_toolchain_outside_the_agents_toolchains_or_through_a_link() {
    let fixture = Fixture::new(AGENT);
    let build = fixture.build("prj_1", "rev_1", "real");
    let toolchains = fixture.data().join("toolchains");
    symlink("/root", toolchains.join("node-link")).unwrap();
    for folder in [fixture.data().join("builds/prj_1"), toolchains.join("node-link"), PathBuf::from("/root")]
    {
        let mut asked = spec("prj_1.rev_1.web", "true", &build);
        asked.toolchain = vec![folder];
        let answer = fixture.service().handle(Request::Start(asked));
        assert!(matches!(answer, Answer::Failed(_)), "took a toolchain it should not: {answer:?}");
    }
}

/// Between the check and runc's mount, the agent's user may put another folder in the build's place: the pin is
/// of the folder the check opened, whatever the path leads to after.
#[test]
fn a_pin_keeps_the_folder_it_was_checked_with_when_the_agent_swaps_the_path() {
    let fixture = Fixture::new(AGENT);
    let build = fixture.build("prj_1", "rev_1", "checked\n");
    let opened = fixture.service().allowed.open(&spec("prj_1.rev_1.web", "true", &build)).unwrap();
    let elsewhere = fixture.dir.path().join("elsewhere");
    std::fs::rename(&build, &elsewhere).unwrap();
    std::fs::create_dir_all(&build).unwrap();
    std::fs::write(build.join("said"), "swapped\n").unwrap();
    let sources = fixture.service().pins.mount("prj_1.rev_1.web", opened).unwrap();
    assert_eq!(std::fs::read_to_string(sources.build.join("said")).unwrap(), "checked\n");
    fixture.service().pins.unmount("prj_1.rev_1.web");
}

/// And the container is made from the pin, at the path the app knows its build by and at `/weft/build`.
#[test]
fn a_container_mounts_its_build_from_the_pin() {
    let fixture = Fixture::new(AGENT);
    let build = fixture.build("prj_1", "rev_1", "checked\n");
    let answer = fixture.service().handle(Request::Start(spec("prj_1.rev_1.web", "sleep 60", &build)));
    assert_eq!(answer, Answer::Done);
    let config = fixture.dir.path().join("home/containers/bundles/prj_1.rev_1.web/config.json");
    let config: serde_json::Value = serde_json::from_slice(&std::fs::read(config).unwrap()).unwrap();
    let mounts = config["mounts"].as_array().unwrap();
    let pin = fixture.dir.path().join("home/pins/prj_1.rev_1.web/build");
    for at in [build.to_str().unwrap(), "/weft/build"] {
        let mounted = mounts.iter().find(|mount| mount["destination"] == at).unwrap();
        assert_eq!(mounted["source"], pin.to_str().unwrap(), "{at}");
    }
}

#[test]
fn takes_away_what_it_pinned_when_the_process_stops() {
    let fixture = Fixture::new(AGENT);
    let build = fixture.build("prj_1", "rev_1", "real");
    assert_eq!(
        fixture.service().handle(Request::Start(spec("prj_1.rev_1.web", "sleep 60", &build))),
        Answer::Done
    );
    assert_eq!(fixture.service().pins.held(), ["prj_1.rev_1.web"]);
    assert_eq!(fixture.service().handle(Request::Stop("prj_1.rev_1.web".to_owned())), Answer::Done);
    assert!(fixture.service().pins.held().is_empty());
}

#[test]
fn answers_only_the_agents_user() {
    // This test runs as root: a service for another user refuses it, and one for root answers.
    let fixture = Fixture::new(AGENT);
    let socket = fixture.dir.path().join("runtime.sock");
    let service = Arc::clone(fixture.service.as_ref().unwrap());
    let path = socket.clone();
    std::thread::spawn(move || service.serve(&path));
    let started = std::time::Instant::now();
    let said = loop {
        match ServiceRuntime::connect(&socket) {
            Ok(_) => panic!("answered root, not the agent's user"),
            Err(e)
                if e.kind() == std::io::ErrorKind::NotFound && started.elapsed() < Duration::from_secs(5) =>
            {
                std::thread::sleep(Duration::from_millis(20));
            }
            Err(e) => break e.to_string(),
        }
    };
    assert!(said.contains("answers only the agent's user"), "{said}");
}

#[test]
fn holds_back_every_call_while_it_is_quieted_to_exit() {
    // A service for root, which this test runs as: it answers once it is no longer held quiet.
    let fixture = Fixture::new(0);
    let service = Arc::clone(fixture.service.as_ref().unwrap());
    let quiet = fixture.service().quiet();
    let (mut ours, theirs) = UnixStream::pair().unwrap();
    let answering = std::thread::spawn(move || service.answer(&theirs));
    service_wire::send(&mut ours, &Request::Processes).unwrap();
    ours.set_read_timeout(Some(Duration::from_millis(300))).unwrap();
    let mut first = [0_u8; 1];
    let held = std::io::Read::read(&mut ours, &mut first).unwrap_err();
    assert!(matches!(held.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut), "{held}");
    drop(quiet);
    ours.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
    let answer: Answer = service_wire::receive(BufReader::new(&ours)).unwrap();
    assert!(matches!(answer, Answer::Processes(_)), "{answer:?}");
    answering.join().unwrap();
}

/// The runtime contract, unchanged, over the agent's side of the service, asked as the agent's user: the test's
/// own thread takes that user's identity once the service runs, so each build the contract makes is that user's.
fn contract() -> (ServiceRuntime, Contracted) {
    let fixture = Fixture::new(AGENT);
    let socket = fixture.dir.path().join("runtime.sock");
    let builds = fixture.data().join("builds/prj_contract");
    std::fs::create_dir_all(&builds).unwrap();
    std::os::unix::fs::chown(&builds, Some(AGENT), Some(AGENT)).unwrap();
    let service = Arc::clone(fixture.service.as_ref().unwrap());
    let path = socket.clone();
    std::thread::spawn(move || service.serve(&path));
    let as_agent = AsAgent::now();
    let started = std::time::Instant::now();
    let runtime = loop {
        match ServiceRuntime::connect(&socket) {
            Ok(runtime) => break runtime,
            Err(e) => assert!(started.elapsed() < Duration::from_secs(5), "the service never answered: {e}"),
        }
        std::thread::sleep(Duration::from_millis(20));
    };
    (runtime, Contracted { builds, _as_agent: as_agent, _fixture: fixture })
}

/// The fixture, dropped once this thread is root again.
struct Contracted {
    builds: PathBuf,
    _as_agent: AsAgent,
    _fixture: Fixture,
}

/// This thread as the agent's user, until dropped: Linux keeps a thread's identity apart from the process's.
struct AsAgent;

impl AsAgent {
    fn now() -> Self {
        let agent = rustix::process::Uid::from_raw(AGENT);
        rustix::thread::set_thread_res_uid(None, agent, None).unwrap();
        Self
    }
}

impl Drop for AsAgent {
    fn drop(&mut self) {
        rustix::thread::set_thread_res_uid(None, rustix::process::Uid::ROOT, None).unwrap();
    }
}

weft_testkit::runtime_contract!(contract(), builds = |guard: &Contracted| guard.builds.clone());

/// A snapshot is the service's to keep and forget: the agent names the process, never where its image is.
#[test]
fn forgets_a_snapshot_when_told_and_when_its_process_starts_afresh() {
    let fixture = Fixture::new(AGENT);
    let image = |id: &str| {
        let image = fixture.dir.path().join("home/snapshots").join(id);
        std::fs::create_dir_all(&image).unwrap();
        std::fs::write(image.join("inventory.img"), "state").unwrap();
        image
    };
    let told = image("prj_1.rev_1.web");
    assert_eq!(fixture.service().handle(Request::ForgetSnapshot("prj_1.rev_1.web".to_owned())), Answer::Done);
    assert!(!told.exists());
    let started = image("prj_1.rev_1.worker");
    let build = fixture.build("prj_1", "rev_1", "real\n");
    let answer = fixture.service().handle(Request::Start(spec("prj_1.rev_1.worker", "sleep 60", &build)));
    assert_eq!(answer, Answer::Done);
    assert!(!started.exists(), "a process started afresh is not the one its snapshot holds");
}

#[path = "service_listening_tests.rs"]
mod listening;
