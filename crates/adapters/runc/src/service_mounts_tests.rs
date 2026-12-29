//! What the runtime service leaves mounted once a service of a team's runs: nothing. The agent shares the server's
//! mounts, and Linux removes no folder something is mounted on.

use super::*;

/// The server's mounts under the folder the runtime service keeps for the service.
fn mounted(fixture: &Fixture) -> Vec<String> {
    let own = fixture.service().pins.dir.join(ID).display().to_string();
    let all = std::fs::read_to_string("/proc/self/mountinfo").unwrap();
    all.lines().filter(|mount| mount.contains(&own)).map(str::to_owned).collect()
}

/// That the service runs, and so does a command in it.
fn runs(service: &RuntimeService) {
    assert_eq!(service.runtime.processes().unwrap(), [(ID.to_owned(), ProcessStatus::Running)]);
    let words = ["/bin/sh", "-c", "echo ran"].map(str::to_owned);
    let ran = service.runtime.run_in(ID, &words, Duration::from_secs(30)).unwrap();
    assert!(ran.succeeded && ran.output_tail.contains("ran"), "{ran:?}");
}

/// The agent puts another image in the place of the one of a service that exited, which nobody has stopped.
#[test]
fn holds_nothing_of_the_agents_folder_once_it_is_started() {
    let fixture = Fixture::new(AGENT);
    let asked =
        service(&fixture, "until [ -e /data/go ]; do sleep 0.1; done; cat /data/go; echo d >/dumps/d");
    start(&fixture, &asked);
    assert_eq!(mounted(&fixture), [""; 0], "it has mounts of its own");
    runs(fixture.service());
    std::fs::write(asked.data.on_server.join("go"), "its data\n").unwrap();
    assert_eq!(printed(fixture.service(), ID), "its data\n");
    assert_eq!(std::fs::read_to_string(asked.dumps.on_server.join("d")).unwrap(), "d\n");
    weft_folders::remove(&asked.rootfs).unwrap();
    start(&fixture, &service(&fixture, "cat /data/go"));
    assert_eq!(printed(fixture.service(), ID), "its data\n");
}

/// A runtime service that ended before it could let go of them leaves that to the next one.
#[test]
fn lets_go_of_what_an_earlier_runtime_service_held_of_a_service_that_runs() {
    let fixture = Fixture::new(AGENT);
    let asked = service(&fixture, SERVES);
    start(&fixture, &asked);
    let earlier = fixture.service();
    earlier.pins.mount_service(ID, &earlier.allowed.open_service(&asked).unwrap()).unwrap();
    assert!(mounted(&fixture).len() >= 3, "{:?}", mounted(&fixture));
    let home = fixture.dir.path().join("home");
    let next = RuntimeService::serving(&home, &fixture.cgroups, earlier.allowed.clone()).unwrap();
    assert_eq!(mounted(&fixture), [""; 0]);
    runs(&next);
}
