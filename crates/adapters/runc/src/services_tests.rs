//! A service's container, made of a small image of the test's own. Real containers: see `runtime_tests.rs`.

use std::io::Write;
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::os::unix::fs::{MetadataExt, symlink};
use std::path::{Path, PathBuf};
use std::time::Duration;

use weft_domain::{AppLimits, ImageConfig};
use weft_ports::{ProcessSpec, ProcessStatus, Runtime, ServiceFolder, ServiceProcess};
use weft_testkit::free_port;
use weft_testkit::time_that_ran::Limit;

use crate::config::{NOBODY, fingerprint};
use crate::image::tests::{image_of, start_on_one_of};
use crate::runtime::RuncRuntime;
use crate::runtime::tests::{Fixture, cgroup, eventually, fixture};

pub(crate) const ID: &str = "svc_1";

/// Who the agent is on the server here: a user neither it nor the image has a name for.
pub(crate) const AGENT: (u32, u32) = (4711, 4712);

/// Adds a line to its data as it starts, and one as it ends, which `INT` alone makes it do; says `up` in between.
const KEEPS: &str = "trap 'echo INT >>/data/ended; exit 0' INT; trap 'echo TERM >>/data/ended' TERM
echo started >>/data/starts; echo up; while :; do sleep 0.1; done";

/// A folder of the server's, `owner`'s.
fn folder(path: &Path, owner: (u32, u32)) -> PathBuf {
    std::fs::create_dir_all(path).unwrap();
    std::os::unix::fs::chown(path, Some(owner.0), Some(owner.1)).unwrap();
    path.to_path_buf()
}

/// The service, running `script` in a new copy of its image, named `copy`; its folders are `owner`'s on the server.
fn service(fixture: &Fixture, copy: &str, script: &str, owner: (u32, u32)) -> ProcessSpec {
    service_in(fixture.dir.path(), copy, script, owner)
}

/// The same, in the data folder `dir` of a test's own, where an agent keeps a service's folders.
pub(crate) fn service_in(dir: &Path, copy: &str, script: &str, owner: (u32, u32)) -> ProcessSpec {
    let dir = dir.join("services").join(ID);
    let rootfs = dir.join(copy);
    for program in ["/bin/sh", "/usr/bin/cat", "/usr/bin/id", "/usr/bin/nc", "/usr/bin/sleep"] {
        image_of(program, &rootfs);
    }
    std::fs::create_dir_all(rootfs.join("etc")).unwrap();
    std::fs::write(rootfs.join("etc/passwd"), "root:x:0:0::/root:/bin/sh").unwrap();
    let words = |words: &[&str]| words.iter().map(|word| (*word).to_owned()).collect();
    let shown = |name: &str| ServiceFolder {
        on_server: folder(&dir.join(name), owner),
        inside: Path::new("/").join(name),
    };
    ProcessSpec {
        limits: AppLimits { memory_mb: 384, cpu_millis: 1500, pids: 77 },
        service: Some(ServiceProcess {
            config: ImageConfig {
                entrypoint: words(&["/bin/sh", "-c"]),
                cmd: words(&[script]),
                env: vec![
                    ("KEPT".to_owned(), "image".to_owned()),
                    ("GREETING".to_owned(), "image".to_owned()),
                ],
                ..ImageConfig::default()
            },
            data: shown("data"),
            dumps: shown("dumps"),
            port: free_port(),
            listens: 5432,
            rootfs,
        }),
        ..crate::runtime::tests::spec(ID, "", &dir)
    }
}

fn of(spec: &ProcessSpec) -> &ServiceProcess {
    spec.service.as_ref().unwrap()
}

/// Starts `spec`, on another port where another test took its own.
fn start(runtime: &RuncRuntime, spec: &ProcessSpec) -> ProcessSpec {
    let ports = std::iter::once(of(spec).port).chain(std::iter::repeat_with(free_port));
    start_on_one_of(ports, runtime, |port| {
        let service = Some(ServiceProcess { port, ..of(spec).clone() });
        ProcessSpec { service, ..spec.clone() }
    })
    .0
}

pub(crate) fn started(runtime: &RuncRuntime, spec: &ProcessSpec) -> ProcessSpec {
    let spec = start(runtime, spec);
    eventually(|| runtime.read_output(ID, 0).0.contains("up\n"));
    spec
}

pub(crate) fn kept(spec: &ProcessSpec, file: &str) -> String {
    std::fs::read_to_string(of(spec).data.on_server.join(file)).unwrap_or_default()
}

/// A runtime over what `fixture`'s left, as an agent's next start makes one.
fn next(fixture: &mut Fixture) {
    fixture.runtime().hand_over();
    drop(fixture.runtime.take());
    fixture.runtime = Some(RuncRuntime::new(fixture.dir.path().join("run"), &fixture.cgroups).unwrap());
}

#[test]
fn runs_as_the_agents_user_with_no_privileges_held_to_its_limits_and_reached_on_the_loopback_alone() {
    let fixture = fixture();
    let runtime = fixture.runtime();
    let private = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let port = private.local_addr().unwrap().port();
    let script = format!(
        "id; echo \"$KEPT $GREETING $HOME\"; cat /proc/self/status; echo dump >/dumps/made && cat /dumps/made
cat /etc/weft/agent.env; nc -z -w 3 127.0.0.1 {port} && echo reached the server; nc -lk 5432 &
until nc -z -w 3 127.0.0.1 5432; do sleep 0.1; done; echo up; wait"
    );
    let spec = started(runtime, &service(&fixture, "image", &script, AGENT));
    let said = runtime.read_output(ID, 0).0;
    assert!(
        said.starts_with("uid=4711(weft) gid=4712(weft) groups=4712(weft)\nimage hello /tmp\n"),
        "{said}"
    );
    for line in ["CapEff:\t0000000000000000", "CapBnd:\t0000000000000000", "NoNewPrivs:\t1", "Seccomp:\t2"] {
        assert!(said.contains(line), "{line}: {said}");
    }
    assert!(said.contains("\ndump\n") && said.contains("/etc/weft/agent.env: No such file"), "{said}");
    assert!(!said.contains("reached the server"), "{said}");

    assert_eq!(runtime.listening(ID), Some(true));
    let mut visitor = TcpStream::connect((Ipv4Addr::LOCALHOST, of(&spec).port)).unwrap();
    visitor.write_all(b"hello from the router\n").unwrap();
    eventually(|| runtime.read_output(ID, 0).0.contains("hello from the router"));
    // Each socket the server listens with on its port, at the address it does: 127.0.0.1's, and no other.
    let tables =
        ["/proc/net/tcp", "/proc/net/tcp6"].map(|table| std::fs::read_to_string(table).unwrap_or_default());
    let on_port = format!(":{:04X}", of(&spec).port);
    let sockets =
        tables.iter().flat_map(|table| table.lines()).map(|line| line.split_whitespace().collect::<Vec<_>>());
    let addresses: Vec<String> = sockets
        .filter(|fields| fields[1].ends_with(&on_port) && fields[3] == "0A")
        .map(|fields| fields[1].trim_end_matches(&on_port).to_owned())
        .collect();
    assert_eq!(addresses, ["0100007F"]);

    let held = |controller: &str, v1: &str, v2: &str| cgroup(&fixture, ID, controller, v1, v2).unwrap();
    assert_eq!(held("memory", "memory.limit_in_bytes", "memory.max"), (384 * 1024 * 1024).to_string());
    assert_eq!(held("pids", "pids.max", "pids.max"), "77");
    let cpu = held("cpu", "cpu.cfs_quota_us", "cpu.max");
    assert_eq!(cpu.split(' ').next(), Some("150000"), "{cpu}");
    let refused = runtime.checkpoint(ID, &fixture.dir.path().join("snapshot")).unwrap_err().to_string();
    assert!(refused.contains("a service is not snapshotted"), "{refused}");
    let refused = runtime.restore(&spec, &fixture.dir.path().join("snapshot")).unwrap_err().to_string();
    assert!(refused.contains("a service is not snapshotted"), "{refused}");
}

/// Under an agent that is root: its folders are root's, whom no service runs as.
#[test]
fn finds_its_data_when_started_again_and_from_a_new_copy_of_its_image() {
    let fixture = fixture();
    let runtime = fixture.runtime();
    let script = "echo \"$(id -u)\" >>/data/starts; cat /data/starts; echo up; while :; do sleep 0.1; done";
    let first = service(&fixture, "image", &format!("trap 'exit 0' INT; {script}"), (0, 0));
    std::fs::write(of(&first).data.on_server.join("starts"), "root's\n").unwrap();
    for _ in 0..2 {
        started(runtime, &first);
        runtime.stop(ID).unwrap();
    }
    weft_folders::remove(&of(&first).rootfs).unwrap();
    let data = std::fs::metadata(&of(&first).data.on_server).unwrap();
    assert_eq!((data.uid(), data.gid()), NOBODY, "handed over, with what was in it");
    let dumps = std::fs::metadata(&of(&first).dumps.on_server).unwrap();
    assert_eq!((dumps.uid(), dumps.gid()), NOBODY);
    let copied = service(&fixture, "copy", &format!("trap 'exit 0' INT; {script}"), NOBODY);
    started(runtime, &copied);
    assert_eq!(runtime.read_output(ID, 0).0, "root's\n65534\n65534\n65534\nup\n");
}

#[test]
fn is_told_to_end_with_int_however_it_is_stopped_and_left_alone_when_nothing_changed() {
    let mut fixture = fixture();
    let spec = started(fixture.runtime(), &service(&fixture, "image", KEEPS, AGENT));
    fixture.runtime().start(&spec).unwrap();
    next(&mut fixture);
    fixture.runtime().start(&spec).unwrap();
    assert_eq!(fixture.runtime().processes().unwrap(), [(ID.to_owned(), ProcessStatus::Running)]);
    assert_eq!((kept(&spec, "starts"), kept(&spec, "ended")), ("started\n".to_owned(), String::new()));

    fixture.runtime().stop(ID).unwrap();
    assert_eq!(kept(&spec, "ended"), "INT\n", "stopped");
    assert_eq!(fixture.runtime().processes().unwrap(), []);
    let spec = started(fixture.runtime(), &spec);
    let moved = Some(ServiceProcess { port: free_port(), ..of(&spec).clone() });
    let spec = started(fixture.runtime(), &ProcessSpec { service: moved, ..spec });
    assert_eq!(kept(&spec, "ended"), "INT\n".repeat(2), "started another way");
    std::fs::remove_file(fixture.runtime().record(ID)).unwrap();
    next(&mut fixture);
    assert_eq!(kept(&spec, "ended"), "INT\n".repeat(3), "found by a runtime with no record of it");
    let spec = started(fixture.runtime(), &spec);
    drop(fixture.runtime.take());
    assert_eq!(kept(&spec, "ended"), "INT\n".repeat(4), "its runtime dropped");
}

/// An app has five seconds. This one takes six, and says it was not cut short.
#[test]
fn has_a_minute_to_end_by_itself() {
    assert_eq!(super::GRACE, Duration::from_secs(60));
    let fixture = fixture();
    let script = "trap 'sleep 6; echo whole >/data/ended; exit 0' INT; echo up; while :; do sleep 0.1; done";
    let spec = started(fixture.runtime(), &service(&fixture, "image", script, AGENT));
    let limit = Limit::of(Duration::from_secs(40));
    fixture.runtime().stop(ID).unwrap();
    assert_eq!(kept(&spec, "ended"), "whole\n");
    assert!(!limit.is_over(), "gone on waiting: {:?}", limit.ran());
}

#[test]
fn is_another_service_with_another_image_folder_or_port() {
    let fixture = fixture();
    let spec = service(&fixture, "image", KEEPS, AGENT);
    let changed = |change: &dyn Fn(&mut ServiceProcess)| {
        let mut other = spec.clone();
        change(other.service.as_mut().unwrap());
        fingerprint(&other)
    };
    let mut all = vec![
        changed(&|_| {}),
        changed(&|service| service.rootfs.push("other")),
        changed(&|service| service.config.cmd.push("other".to_owned())),
        changed(&|service| service.data.on_server.push("other")),
        changed(&|service| service.data.inside.push("other")),
        changed(&|service| service.dumps.on_server.push("other")),
        changed(&|service| service.dumps.inside.push("other")),
        changed(&|service| service.port += 1),
        changed(&|service| service.listens += 1),
    ];
    assert_eq!(all[0], fingerprint(&spec));
    all.sort();
    all.dedup();
    assert_eq!(all.len(), 9);
}

#[test]
fn is_refused_where_no_service_runs_in_the_words_that_say_why() {
    let mut fixture = fixture();
    assert_eq!(fixture.runtime().runs_services(), Ok(()));
    let spec = service(&fixture, "image", KEEPS, AGENT);
    let mut refused = |change: fn(&mut RuncRuntime), word: &str| {
        let runtime = fixture.runtime.as_mut().unwrap();
        change(runtime);
        let why = runtime.runs_services().unwrap_err();
        assert!(why.contains(word), "{why}");
        assert!(runtime.start(&spec).unwrap_err().to_string().ends_with(&why));
        assert!(runtime.processes().unwrap().is_empty() && !runtime.bundle(ID).exists());
    };
    refused(|runtime| runtime.host.root = false, "root");
    refused(
        |runtime| {
            runtime.host.root = true;
            runtime.oci.engine = crate::Engine::Gvisor { platform: None };
        },
        "gVisor",
    );
}

/// Its data folder gone, as a delete leaves it, a start that comes late makes neither it nor a container (decision
/// 2051).
#[test]
fn is_not_started_without_its_data_folder() {
    let fixture = fixture();
    let spec = service(&fixture, "image", KEEPS, AGENT);
    let data = &of(&spec).data.on_server;
    let refused = || {
        let why = fixture.runtime().start(&spec).unwrap_err().to_string();
        assert!(why.contains(&format!("{} is not a folder", data.display())), "{why}");
        assert_eq!(fixture.runtime().processes().unwrap(), []);
    };
    std::fs::remove_dir(data).unwrap();
    refused();
    assert!(!data.exists());
    symlink(&of(&spec).dumps.on_server, data).unwrap();
    refused();
}

#[test]
fn writes_its_names_nowhere_but_in_the_image_when_the_images_are_links() {
    let fixture = fixture();
    let runtime = fixture.runtime();
    let outside = folder(&fixture.dir.path().join("outside"), (0, 0));
    std::fs::write(outside.join("passwd"), "the server's").unwrap();
    let untouched = || {
        assert_eq!(std::fs::read_dir(&outside).unwrap().count(), 1);
        assert_eq!(std::fs::read_to_string(outside.join("passwd")).unwrap(), "the server's");
        assert_eq!(std::fs::metadata(outside.join("passwd")).unwrap().uid(), 0);
    };
    let spec = service(&fixture, "image", "id; echo up; sleep 60", AGENT);
    let etc = of(&spec).rootfs.join("etc");
    std::fs::remove_file(etc.join("passwd")).unwrap();
    symlink(outside.join("passwd"), etc.join("passwd")).unwrap();
    symlink("../../../../outside/group", etc.join("group")).unwrap();
    started(runtime, &spec);
    assert!(runtime.read_output(ID, 0).0.starts_with("uid=4711(weft) gid=4712(weft)"));
    untouched();

    let spec = service(&fixture, "copy", "id; echo up; sleep 60", AGENT);
    let etc = of(&spec).rootfs.join("etc");
    std::fs::remove_dir_all(&etc).unwrap();
    symlink(&outside, &etc).unwrap();
    // The first ends only when it is killed, which this test need not wait for.
    drop(runtime.call(["kill", ID, "KILL"]));
    let why = runtime.start(&spec).unwrap_err().to_string();
    assert!(why.contains("the image's /etc is not a folder in the image"), "{why}");
    untouched();
}

#[test]
fn keeps_the_names_its_image_has_and_adds_only_the_one_it_lacks() {
    let dir = weft_testkit::TempDir::new("service-names");
    let etc = dir.path().join("etc");
    std::fs::create_dir_all(&etc).unwrap();
    std::fs::write(etc.join("passwd"), "root:x:0:0::/root:/bin/sh\nweft:x:9:9::/:/bin/sh").unwrap();
    std::fs::write(etc.join("group"), "db:x:4712:").unwrap();
    for _ in 0..2 {
        super::name(&weft_folders::folder_in_root(dir.path(), "etc").unwrap(), AGENT).unwrap();
        let read = |file: &str| std::fs::read_to_string(etc.join(file)).unwrap();
        assert_eq!(read("passwd"), "root:x:0:0::/root:/bin/sh\nweft:x:4711:4712::/tmp:/bin/sh\n");
        assert_eq!(read("group"), "db:x:4712:", "it has one for the group");
    }
}
