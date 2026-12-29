//! A service of a team's, such as its database (decision 2051), asked of the runtime service: only from its own folders
//! in the agent's data folder, as they were found, and never as root. Each way the agent's user could ask for more is
//! tried here.

use std::os::unix::fs::{chown, symlink};

use weft_domain::EnvTarget;
use weft_ports::ProcessStatus;
use weft_testkit::free_port;

use super::*;
use crate::service_wire::ServiceSpec;
use crate::services::tests::{ID, service_in};

const SERVES: &str = "trap 'exit 0' INT; echo up; while :; do sleep 0.1; done";

/// The service `ID` as the agent keeps it: its folders in `fixture`'s data folder, the agent's user's with all in them.
fn process(fixture: &Fixture, script: &str) -> ProcessSpec {
    let spec = service_in(&fixture.data(), "rootfs", script, (AGENT, AGENT));
    given(&spec.service.as_ref().unwrap().rootfs);
    spec
}

fn given(folder: &Path) {
    weft_folders::Folder::open(folder).unwrap().give((AGENT, AGENT)).unwrap();
}

fn service(fixture: &Fixture, script: &str) -> ServiceSpec {
    ServiceSpec::of(&process(fixture, script)).unwrap()
}

/// Starts `spec`, on another port where another test took its own.
fn start(fixture: &Fixture, spec: &ServiceSpec) {
    for port in std::iter::once(spec.port).chain(std::iter::repeat_with(free_port)).take(5) {
        let asked = ServiceSpec { port, ..spec.clone() };
        match fixture.service().handle(Request::StartService(asked)) {
            Answer::Failed(why) if why.contains("Address already in use") => {}
            answer => return assert_eq!(answer, Answer::Done),
        }
    }
    panic!("every port was taken");
}

/// That `change` to what would have been started is refused, `saying` why, and that nothing was run or pinned.
fn refuses(fixture: &Fixture, saying: &str, change: impl FnOnce(&mut ServiceSpec)) {
    let mut asked = service(fixture, SERVES);
    change(&mut asked);
    refused(fixture.service().handle(Request::StartService(asked)), saying);
    assert!(fixture.service().runtime.processes().unwrap().is_empty());
    assert!(fixture.service().pins.held().is_empty());
}

/// Each of the three folders a service names, to change.
const FOLDERS: [fn(&mut ServiceSpec) -> &mut PathBuf; 3] =
    [|spec| &mut spec.rootfs, |spec| &mut spec.data.on_server, |spec| &mut spec.dumps.on_server];

#[test]
fn refuses_a_folder_elsewhere_or_named_with_dots() {
    let fixture = Fixture::new(AGENT);
    let own = fixture.data().join("services").join(ID);
    let build = fixture.build("prj_1", "rev_1", "real");
    std::fs::create_dir_all(own.join("data/deeper")).unwrap();
    for folder in FOLDERS {
        for elsewhere in
            [Path::new("/etc"), Path::new("services/svc_1/data"), &build, &own, &own.join("data/deeper")]
        {
            refuses(&fixture, "is not a folder of", |spec| *folder(spec) = elsewhere.to_path_buf());
        }
        for dotted in ["./data", "data/.", "../svc_1/data", "data/..", "data/../../svc_2/data"] {
            refuses(&fixture, "is not named without", |spec| *folder(spec) = own.join(dotted));
        }
    }
}

#[test]
fn refuses_a_folder_reached_through_a_link() {
    let fixture = Fixture::new(AGENT);
    let services = fixture.data().join("services");
    service(&fixture, SERVES);
    symlink("/etc", services.join(ID).join("link")).unwrap();
    symlink(services.join(ID).join("data"), services.join(ID).join("own")).unwrap();
    for folder in FOLDERS {
        for link in ["link", "own"] {
            let link = services.join(ID).join(link);
            refuses(&fixture, "with no link on the way", |spec| *folder(spec) = link);
        }
    }
    // The service's own folder a link to another's.
    symlink(services.join(ID), services.join("svc_link")).unwrap();
    refuses(&fixture, "with no link on the way", |spec| {
        spec.id = "svc_link".to_owned();
        for folder in FOLDERS {
            let name = folder(spec).file_name().unwrap().to_owned();
            *folder(spec) = services.join("svc_link").join(name);
        }
    });
}

#[test]
fn refuses_a_folder_of_another_service() {
    let fixture = Fixture::new(AGENT);
    let other = fixture.data().join("services/svc_2/data");
    std::fs::create_dir_all(&other).unwrap();
    chown(&other, Some(AGENT), Some(AGENT)).unwrap();
    for folder in FOLDERS {
        refuses(&fixture, "services/svc_1", |spec| *folder(spec) = other.clone());
    }
}

#[test]
fn refuses_a_folder_that_is_somebody_elses() {
    let fixture = Fixture::new(AGENT);
    for owner in [0, 1000] {
        let folder = fixture.data().join("services").join(ID).join(format!("of-{owner}"));
        std::fs::create_dir_all(&folder).unwrap();
        chown(&folder, Some(owner), Some(owner)).unwrap();
        for named in FOLDERS {
            refuses(&fixture, "is not the agent's user's", |spec| *named(spec) = folder.clone());
        }
    }
}

#[test]
fn refuses_a_port_that_is_not_wefts_to_give() {
    let fixture = Fixture::new(AGENT);
    for port in [0, 22, 5432, 19_999, 30_000] {
        refuses(&fixture, "is not a port Weft gives", |spec| spec.port = port);
    }
    for port in [0, 80, 1023] {
        refuses(&fixture, "is not a port a service listens on", |spec| spec.listens = port);
    }
}

#[test]
fn refuses_an_id_that_is_no_process_id() {
    let fixture = Fixture::new(AGENT);
    for id in ["", "..", "../svc_1", "svc_1/../svc_2", "/etc"] {
        refuses(&fixture, "is not a process id", |spec| spec.id = id.to_owned());
    }
}

/// runc, which is root, makes and writes to these as it makes the container.
#[test]
fn refuses_to_show_a_folder_where_runc_makes_its_own() {
    let fixture = Fixture::new(AGENT);
    for inside in
        ["/", "data", "", "/data/../proc", "/./data", "/proc", "/proc/self", "/sys/fs", "/dev", "/tmp/data"]
    {
        let saying = "is not where a service is shown a folder";
        refuses(&fixture, saying, |spec| spec.data.inside = inside.into());
        refuses(&fixture, saying, |spec| spec.dumps.inside = inside.into());
    }
}

/// Between the check and the start, the agent's user may put another folder in the place of each.
#[test]
fn runs_from_the_folders_it_checked_when_the_agent_swaps_them() {
    let fixture = Fixture::new(AGENT);
    let spec = service(&fixture, SERVES);
    let folders = [&spec.rootfs, &spec.data.on_server, &spec.dumps.on_server];
    for folder in folders {
        std::fs::write(folder.join("said"), "checked").unwrap();
    }
    let opened = fixture.service().allowed.open_service(&spec).unwrap();
    for folder in folders {
        std::fs::rename(folder, folder.with_extension("checked")).unwrap();
        symlink("/etc", folder).unwrap();
    }
    let sources = fixture.service().pins.mount_service(ID, &opened).unwrap();
    for pin in [&sources.rootfs, &sources.data, &sources.dumps] {
        assert_eq!(std::fs::read_to_string(pin.join("said")).unwrap(), "checked");
    }

    // The runtime makes its container of those alone.
    let runtime = &fixture.service().runtime;
    runtime.pin(ID, Pinned::Service(sources.clone()));
    let process = spec.process();
    runtime.prepare(&process).unwrap();
    runtime.write_config(&process, None).unwrap();
    let config = std::fs::read_to_string(runtime.bundle(ID).join("config.json")).unwrap();
    assert!(!config.contains(fixture.data().to_str().unwrap()), "{config}");
    let config: serde_json::Value = serde_json::from_str(&config).unwrap();
    assert_eq!(config["root"]["path"], sources.rootfs.to_str().unwrap());
    // Its data and its dumps are in that root already, and runc is told of neither.
    for at in ["/data", "/dumps"] {
        let shown = sources.rootfs.join(at.trim_start_matches('/')).join("said");
        assert_eq!(std::fs::read_to_string(shown).unwrap(), "checked", "{at}");
        assert!(
            config["mounts"].as_array().unwrap().iter().all(|mount| mount["destination"] != at),
            "{config}"
        );
    }
    fixture.service().unpin(ID);
}

/// The wire has no place for a user: what is sent beside is read past.
#[test]
fn never_runs_as_root_whatever_the_request_says() {
    let fixture = Fixture::new(AGENT);
    let script = "id -u; id -g; cat /proc/self/status; echo kept >/data/kept; echo dumped >/dumps/dumped";
    let asked = service(&fixture, script);
    let mut line = serde_json::to_value(Request::StartService(asked.clone())).unwrap();
    for place in ["/start_service", "/start_service/config"] {
        let place = line.pointer_mut(place).unwrap().as_object_mut().unwrap();
        for name in ["user", "User", "uid", "gid"] {
            place.insert(name.to_owned(), serde_json::json!("0"));
        }
    }
    let Request::StartService(read) = serde_json::from_value(line).unwrap() else {
        panic!("another request")
    };
    assert_eq!(read, asked);
    start(&fixture, &read);
    let said = printed(fixture.service(), ID);
    assert!(said.starts_with(&format!("{AGENT}\n{AGENT}\n")), "{said}");
    for line in ["CapEff:\t0000000000000000", "CapBnd:\t0000000000000000", "NoNewPrivs:\t1"] {
        assert!(said.contains(line), "{line}: {said}");
    }
    let on_server = |path: &str| {
        let path = fixture.data().join("services").join(ID).join(path);
        (std::fs::read_to_string(&path).unwrap(), std::fs::metadata(&path).unwrap().uid())
    };
    assert_eq!(on_server("data/kept"), ("kept\n".to_owned(), AGENT));
    assert_eq!(on_server("dumps/dumped"), ("dumped\n".to_owned(), AGENT));
    assert_eq!(fixture.service().handle(Request::Stop(ID.to_owned())), Answer::Done);
    assert!(fixture.service().pins.held().is_empty(), "its pins go with it");
}

/// The image is somebody else's, and root writes its names in it.
#[test]
fn writes_through_no_link_of_the_image() {
    let fixture = Fixture::new(AGENT);
    let outside = fixture.dir.path().join("outside");
    std::fs::create_dir_all(&outside).unwrap();
    for name in ["passwd", "group", "hosts"] {
        std::fs::write(outside.join(name), "the server's").unwrap();
    }
    let untouched = |of: &str| {
        for name in ["passwd", "group", "hosts"] {
            assert_eq!(std::fs::read_to_string(outside.join(name)).unwrap(), "the server's", "{of}");
            assert_eq!(std::fs::metadata(outside.join(name)).unwrap().uid(), 0, "{of}");
        }
        assert_eq!(std::fs::read_dir(&outside).unwrap().count(), 3, "{of}");
    };
    for link in ["etc", "etc/passwd", "etc/group"] {
        let spec = service(&fixture, SERVES);
        let at = spec.rootfs.join(link);
        drop(std::fs::remove_dir_all(&at).or_else(|_| std::fs::remove_file(&at)));
        symlink(outside.join(link.trim_start_matches("etc").trim_start_matches('/')), &at).unwrap();
        if link == "etc" {
            let answer = fixture.service().handle(Request::StartService(spec.clone()));
            refused(answer, "the image's /etc is not a folder in the image");
        } else {
            // What it writes there is inside the image.
            start(&fixture, &spec);
        }
        untouched(link);
        assert_eq!(fixture.service().handle(Request::Stop(ID.to_owned())), Answer::Done);
        weft_folders::remove(&spec.rootfs).unwrap();
    }
}

/// runc takes a link at a mount point for the container's: to `/dev`, it would show the folder there, and make its
/// devices in it as root.
#[test]
fn shows_a_folder_through_no_link_of_the_image() {
    let fixture = Fixture::new(AGENT);
    let asked = service(&fixture, SERVES);
    let link = asked.rootfs.join("link");
    let outside = fixture.dir.path().join("outside");
    std::fs::create_dir_all(&outside).unwrap();
    let shown: [fn(&mut ServiceSpec) -> &mut PathBuf; 2] =
        [|spec| &mut spec.data.inside, |spec| &mut spec.dumps.inside];
    for to in ["/dev", "/sys", "/dev/shm", "/proc", "dev", "etc", outside.to_str().unwrap()] {
        symlink(to, &link).unwrap();
        for inside in ["/link", "/link/deeper"] {
            for folder in shown {
                let mut spec = asked.clone();
                *folder(&mut spec) = inside.into();
                let answer = fixture.service().handle(Request::StartService(spec));
                refused(answer, &format!("cannot show a folder at the image's {inside}"));
                assert!(fixture.service().runtime.processes().unwrap().is_empty());
                assert!(fixture.service().pins.held().is_empty());
                for untouched in [&asked.data.on_server, &asked.dumps.on_server, &outside] {
                    assert_eq!(std::fs::read_dir(untouched).unwrap().count(), 0, "{to} {inside}");
                }
            }
        }
        std::fs::remove_file(&link).unwrap();
    }
}

/// On a server whose mounts are shared, as systemd's are, one made in a copy of a mount is made in every other too.
#[test]
fn shows_its_folders_in_its_own_container_alone() {
    let fixture = Fixture::new(AGENT);
    let on_server = fixture.data();
    rustix::mount::mount_bind(&on_server, &on_server).unwrap();
    rustix::mount::mount_change(&on_server, rustix::mount::MountPropagationFlags::SHARED).unwrap();
    let mut asked = service(&fixture, "cat /made/for/it/said /proc/self/mountinfo");
    asked.data.inside = "/made/for/it".into();
    std::fs::write(asked.data.on_server.join("said"), "its data\n").unwrap();
    start(&fixture, &asked);
    let said = printed(fixture.service(), ID);
    assert!(said.starts_with("its data\n"), "{said}");
    for inside in ["/made/for/it", "/dumps"] {
        let mount = said.lines().find(|line| line.split(' ').nth(4) == Some(inside));
        assert!(mount.is_some_and(|mount| mount.contains(" rw,nosuid,nodev")), "{inside}: {said}");
        let at = asked.rootfs.join(inside.trim_start_matches('/'));
        assert_eq!(std::fs::read_dir(&at).unwrap().count(), 0, "{inside} is mounted on the server");
        assert_eq!(std::fs::metadata(&at).unwrap().uid(), AGENT, "{inside}");
    }
    assert_eq!(fixture.service().handle(Request::Stop(ID.to_owned())), Answer::Done);
    let mounts = std::fs::read_to_string("/proc/self/mountinfo").unwrap();
    let pins = fixture.service().pins.dir.display().to_string();
    assert!(!mounts.contains(&pins), "{mounts}");
    rustix::mount::unmount(&on_server, rustix::mount::UnmountFlags::DETACH).unwrap();
}

/// What is asked of a running one is answered as for an app, through the agent's side of the wire.
#[test]
fn is_listed_held_to_its_limits_and_listened_for_as_an_app_is() {
    let kept = TempDir::new("service-snapshot");
    let fixture = Fixture::new(AGENT);
    let asked = process(&fixture, "trap 'exit 0' INT; nc -lk 5432 & echo up; while :; do sleep 0.1; done");
    let (runtime, _as_agent) = asked_as_the_agent(fixture);
    assert_eq!(runtime.runs_services(), Ok(()));
    let ports =
        std::iter::once(asked.service.as_ref().unwrap().port).chain(std::iter::repeat_with(free_port));
    let started = ports.take(5).any(|port| {
        let mut spec = asked.clone();
        spec.service.as_mut().unwrap().port = port;
        runtime.start(&spec).map_err(|e| assert!(e.to_string().contains("already in use"), "{e}")).is_ok()
    });
    assert!(started, "every port was taken");
    assert_eq!(runtime.processes().unwrap(), [(ID.to_owned(), ProcessStatus::Running)]);
    // `nc` may listen before the shell that started it says anything.
    crate::runtime::tests::eventually(|| {
        runtime.listening(ID) == Some(true) && runtime.read_output(ID, 0).0 == "up\n"
    });
    assert_eq!(runtime.output_tail(ID), "up");
    let limits = AppLimits::for_environment(EnvTarget::Preview);
    runtime.limit(ID, limits).unwrap();
    assert_eq!(runtime.held_to(ID).unwrap().limits, limits);
    assert!(runtime.usage(ID).is_some() && !runtime.pids(ID).unwrap().is_empty());
    let snapshot = kept.path().join("snapshot");
    assert!(runtime.checkpoint(ID, &snapshot).unwrap_err().to_string().contains("is not snapshotted"));
    assert!(runtime.restore(&asked, &snapshot).unwrap_err().to_string().contains("is not snapshotted"));
    runtime.stop(ID).unwrap();
    assert_eq!(runtime.processes().unwrap(), []);
}

/// The contract of a runtime that runs services, over the agent's side of the service, as `contract` is.
fn contract_with_a_service() -> (ServiceRuntime, (ProcessSpec, Contracted)) {
    let fixture = Fixture::new(AGENT);
    let spec = process(&fixture, SERVES);
    let (runtime, asked) = asked_as_the_agent(fixture);
    (runtime, (spec, asked))
}

weft_testkit::runtime_services_contract!(
    contract_with_a_service(),
    service = |guard: &(ProcessSpec, Contracted)| guard.0.clone(),
    builds = |guard: &(ProcessSpec, Contracted)| guard.1.builds.clone()
);

#[path = "service_mounts_tests.rs"]
mod mounts;
