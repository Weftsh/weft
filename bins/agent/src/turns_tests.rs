//! What is done to different apps at once, as `specs/tla/AppTurns.tla` holds it: each test names the broken version of
//! the model that it is of.

use std::sync::Arc;
use std::time::Duration;

use serde_json::json;
use weft_adapter_fakes::{ManualClock, MemoryRuntime};
use weft_contracts::Upstreams;
use weft_domain::{ConfigKind, DeploySpec, Service, ServiceKind};
use weft_ports::{ProcessStatus, Runtime};
use weft_testkit::TempDir;
use weft_testkit::time_that_ran::Limit;

use super::super::Apps;
use super::Turns;
use crate::moves::Here;

const SLOW: &str = "prj_slow/rev_1";
const SLOW_WEB: &str = "prj_slow.rev_1.web";
const ASLEEP: &str = "prj_asleep/rev_1";
const FULL: &str = "prj_full/rev_1";

fn web() -> DeploySpec {
    let mut spec = DeploySpec::empty(ConfigKind::Procfile);
    let (name, command) = ("web".to_owned(), "node server.js".to_owned());
    spec.services.push(Service { name, command, kind: ServiceKind::Web });
    spec
}

/// A server that runs a web app of each project in `routed`, each of which listens at once.
struct Server {
    data: TempDir,
    runtime: Arc<MemoryRuntime>,
    apps: Apps,
}

impl Server {
    fn running(name: &str, routed: &[&str]) -> Self {
        let (data, runtime) = (TempDir::new(name), Arc::new(MemoryRuntime::default()));
        runtime.all_listen_but(&[]);
        let route = |app: &&str| {
            let (project, revision) = app.split_once('/').unwrap();
            let builds = data.path().join("builds").join(project);
            std::fs::create_dir_all(builds.join(revision)).unwrap();
            let spec = serde_json::to_vec(&web()).unwrap();
            std::fs::write(builds.join(format!("{revision}.deploy.json")), spec).unwrap();
            let host = format!("{project}.weft.test");
            json!({"host": host, "project": project, "revision": revision, "environment": "production"})
        };
        let routes: Vec<_> = routed.iter().map(route).collect();
        std::fs::write(data.path().join("routes.json"), json!({ "routes": routes }).to_string()).unwrap();
        // Far longer than any test takes: what waits for the slow app to listen waits for the test to end it.
        let (minute, clock) = (Duration::from_secs(60), Box::new(ManualClock::at(1_000)));
        let apps = Apps::new(data.path().to_path_buf(), Box::new(Arc::clone(&runtime)), minute, clock);
        assert!(apps.keep_routed(true).is_empty());
        Self { data, runtime, apps }
    }

    fn runs(&self, app: &str) -> bool {
        let id = format!("{}.web", app.replace('/', "."));
        self.runtime.processes().unwrap().contains(&(id, ProcessStatus::Running))
    }

    /// Ends process `id`, which never listened, until what waits for it is over: a wake then tries it afresh once.
    fn ends<T>(&self, id: &str, waits: &std::thread::ScopedJoinHandle<'_, T>) {
        soon(|| {
            self.runtime.exit(id, Some(1), "it never listened");
            waits.is_finished()
        });
    }

    /// The port `app`'s process was given.
    fn port(&self, app: &str) -> u16 {
        let spec = self.runtime.spec(&format!("{}.web", app.replace('/', "."))).unwrap();
        spec.env.iter().find(|(name, _)| name == "PORT").unwrap().1.parse().unwrap()
    }

    /// What the router is told.
    fn told(&self) -> Upstreams {
        serde_json::from_slice(&std::fs::read(self.data.path().join("upstreams.json")).unwrap()).unwrap()
    }
}

/// Whether `so` within a few seconds.
fn soon(so: impl Fn() -> bool) -> bool {
    let limit = Limit::of(Duration::from_secs(5));
    while !so() {
        if limit.is_over() {
            return false;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    true
}

/// What starts the slow app, each time until it listens or ends.
type Starts = (&'static str, fn(&Server), fn(&Apps));

const STARTS: [Starts; 3] = [
    (
        "launched",
        |_| {},
        |apps| {
            apps.building(SLOW.to_owned());
            let launched = apps.launch(("prj_slow", "rev_1"), &web(), 1, crate::tests::LIVE, false, None);
            launched.unwrap_err();
        },
    ),
    (
        "woken",
        |server| server.apps.freeze(SLOW).unwrap(),
        |apps| {
            apps.wake(SLOW).unwrap_err();
        },
    ),
    (
        "restarted",
        |server| server.runtime.exit(SLOW_WEB, Some(1), "crashed"),
        |apps| {
            apps.keep_routed_unless_busy();
        },
    ),
];

/// "one": every wake on a server once waited for as long as another app's start did, up to a minute, and so did the disk
/// floor. "deletes": while any app is started, no build is deleted.
#[test]
fn an_app_is_woken_and_another_stopped_for_the_disk_while_a_third_is_waited_for() {
    for (how, before, start) in STARTS {
        let routed: &[&str] = if how == "launched" { &[ASLEEP, FULL] } else { &[ASLEEP, FULL, SLOW] };
        let server = Server::running(&format!("agent-turns-{how}"), routed);
        let (apps, runtime) = (&server.apps, &server.runtime);
        apps.freeze(ASLEEP).unwrap();
        before(&server);
        runtime.all_listen_but(&[SLOW_WEB]);
        std::thread::scope(|scope| {
            let slow = scope.spawn(|| start(apps));
            let started = soon(|| server.runs(SLOW));
            let woken = scope.spawn(|| apps.wake(ASLEEP));
            let stopped = scope.spawn(|| apps.stop_for_disk(FULL, "this server's disk is nearly full"));
            let in_time = soon(|| woken.is_finished() && stopped.is_finished());
            let (waits, nothing_deleted) = (!slow.is_finished(), apps.turn_if_free().is_none());
            server.ends(SLOW_WEB, &slow);
            assert!(started && in_time && waits, "{how}: waited for it: {started} {in_time} {waits}");
            assert!(nothing_deleted, "{how}: a build may be deleted while an app is started");
            assert_eq!((woken.join().unwrap(), stopped.join().unwrap()), (Ok(()), Ok(())), "{how}");
        });
        assert!(server.runs(ASLEEP) && !server.runs(FULL), "{how}");
        let told = server.told();
        assert_eq!(told.upstreams[ASLEEP], [format!("127.0.0.1:{}", server.port(ASLEEP))], "{how}");
        assert!(!told.upstreams.contains_key(FULL) && told.filled_disk.contains(FULL), "{how}");
        assert!(apps.turn_if_free().is_some(), "{how}: a turn was never given back");
    }
}

/// "unclaimed" and "restores": the port of an app that does not listen yet is no other's, whether it was picked for it
/// or is the one its snapshot had.
#[test]
fn the_port_of_an_app_that_is_being_started_is_given_to_no_other() {
    for (how, before, start) in STARTS {
        let routed: &[&str] = if how == "launched" { &[] } else { &[SLOW] };
        let server = Server::running(&format!("agent-turns-port-{how}"), routed);
        let had = routed.first().map(|_| server.port(SLOW));
        before(&server);
        server.runtime.all_listen_but(&[SLOW_WEB]);
        std::thread::scope(|scope| {
            let slow = scope.spawn(|| start(&server.apps));
            let started = soon(|| server.runs(SLOW));
            let (port, taken) = (server.port(SLOW), server.apps.ports_in_use());
            server.ends(SLOW_WEB, &slow);
            assert!(started && taken.contains(&port), "{how}: {port} could be given to another: {taken:?}");
            assert!(how != "woken" || Some(port) == had, "woken on another port than its snapshot had");
        });
    }
}

/// "freezes": nor is the one its snapshot will have, while that is taken.
#[test]
fn the_port_of_an_app_that_is_being_frozen_is_given_to_no_other() {
    let server = Server::running("agent-turns-port-frozen", &[ASLEEP, FULL]);
    let port = server.port(ASLEEP);
    std::thread::scope(|scope| {
        let checkpoint = server.runtime.hold_checkpoints();
        let freezing = scope.spawn(|| server.apps.freeze(ASLEEP));
        let begun = soon(|| !server.apps.listening().contains_key("prj_asleep.rev_1.web"));
        // Another app's change has the table written without it meanwhile.
        let stopped = scope.spawn(|| server.apps.stop_for_disk(FULL, "this server's disk is nearly full"));
        let written = soon(|| !server.told().upstreams.contains_key(ASLEEP));
        let taken = server.apps.ports_in_use();
        drop(checkpoint);
        assert_eq!((freezing.join().unwrap(), stopped.join().unwrap()), (Ok(()), Ok(())));
        assert!(begun && written && taken.contains(&port), "{begun} {written} {port}: {taken:?}");
    });
    assert!(server.apps.ports_in_use().contains(&port), "it wakes on it");
}

/// "letsgo": the router still sends an app's visitors to its port until the table says otherwise.
#[test]
fn a_port_is_given_again_only_once_the_table_no_longer_names_it() {
    let server = Server::running("agent-turns-port-told", &[FULL]);
    let port = server.port(FULL);
    server.apps.stop("prj_full.rev_1.web");
    assert!(server.apps.ports_in_use().contains(&port), "the table still names it");
    server.apps.write_upstreams().unwrap();
    assert!(!server.apps.ports_in_use().contains(&port));
}

/// "copies": of tables written at once, the last written holds every change, and none is older than the one before it.
#[test]
fn a_table_written_beside_others_loses_no_apps_change() {
    let server = Server::running("agent-turns-table", &[]);
    let (apps, each) = (&server.apps, 40_u16);
    let written = |of: u16| {
        for n in 0..each {
            let app = format!("prj_{of}/rev_{n}");
            apps.listening().insert(format!("prj_{of}.rev_{n}.web"), (app.clone(), 20_000 + of * each + n));
            let generation = apps.write_upstreams().unwrap();
            let told = server.told();
            assert!(told.upstreams.contains_key(&app), "{app} was lost");
            assert!(told.generation >= generation, "{} was written over {generation}", told.generation);
        }
    };
    std::thread::scope(|scope| {
        for of in 0..4 {
            scope.spawn(move || written(of));
        }
    });
    assert_eq!(server.told().upstreams.len(), usize::from(4 * each));
}

/// "blind": the house-keeping starts one crashed app after another, and one that was frozen or stopped while it waited
/// for the one before stays as it is.
#[test]
fn an_app_frozen_or_stopped_while_the_house_keeping_waits_for_another_is_not_started() {
    // The first in order is waited for.
    let (first, frozen, stopped) = ("prj_a/rev_1", ASLEEP, FULL);
    let server = Server::running("agent-turns-blind", &[first, frozen, stopped]);
    let (apps, runtime) = (&server.apps, &server.runtime);
    for app in [first, frozen, stopped] {
        runtime.exit(&format!("{}.web", app.replace('/', ".")), Some(1), "crashed");
    }
    runtime.all_listen_but(&["prj_a.rev_1.web"]);
    std::thread::scope(|scope| {
        let keeping = scope.spawn(|| apps.keep_routed_unless_busy());
        let started = soon(|| server.runs(first));
        let others = scope.spawn(|| (apps.freeze(frozen), apps.stop_for_disk(stopped, "this disk is full")));
        let in_time = soon(|| others.is_finished());
        runtime.exit("prj_a.rev_1.web", Some(1), "it never listened");
        assert_eq!(others.join().unwrap(), (Ok(()), Ok(())));
        assert_eq!(keeping.join().unwrap().len(), 1, "only the first could not start");
        assert!(started && in_time, "they waited for the first: {started} {in_time}");
    });
    assert!(!server.runs(frozen) && !server.runs(stopped), "started all the same");
}

/// "cleans": what the house-keeping does beside a turn leaves that turn's app alone.
#[test]
fn the_house_is_kept_beside_a_launch_a_wake_and_a_freeze() {
    let server = Server::running("agent-turns-house", &[ASLEEP, FULL, SLOW]);
    let (apps, runtime) = (&server.apps, &server.runtime);
    let crashes = || {
        runtime.exit("prj_full.rev_1.web", Some(1), "crashed");
        assert_eq!(apps.keep_routed_unless_busy(), [""; 0]);
        server.runs(FULL)
    };
    let port = server.port(SLOW);
    std::thread::scope(|scope| {
        let checkpoint = runtime.hold_checkpoints();
        let freezing = scope.spawn(|| apps.freeze(SLOW));
        let begun = soon(|| apps.is_frozen("prj_slow", "rev_1"));
        // What a checkpoint has written so far, with no record yet.
        let image = apps.snapshots.image(SLOW_WEB);
        std::fs::create_dir_all(&image).unwrap();
        let kept = crashes();
        assert!(image.is_dir(), "the image went while its checkpoint was made");
        drop(checkpoint);
        assert_eq!(freezing.join().unwrap(), Ok(()));
        assert!(begun && kept, "a crashed app waited for a freeze: {begun} {kept}");
        assert_eq!(apps.snapshots.ports(), [port].into(), "its record went");
    });
    runtime.all_listen_but(&[SLOW_WEB]);
    std::thread::scope(|scope| {
        let waking = scope.spawn(|| apps.wake(SLOW));
        let begun = soon(|| server.runs(SLOW));
        assert_eq!(apps.keep_routed(false), [""; 0]);
        let left = server.runs(SLOW);
        runtime.all_listen_but(&[]);
        assert_eq!(waking.join().unwrap(), Ok(()));
        assert!(begun && left, "an app being woken was stopped: {begun} {left}");
    });
    assert_eq!(runtime.restored(), [SLOW_WEB]);
    assert!(server.told().upstreams.contains_key(SLOW));
}

/// "follows": an app that began to listen after the house-keeping had listed what runs is not taken for down.
#[test]
fn an_app_whose_turn_is_taken_is_not_taken_out_of_the_table_for_not_being_listed() {
    let server = Server::running("agent-turns-follows", &[ASLEEP, FULL]);
    let apps = &server.apps;
    let turn = apps.turns.of(ASLEEP);
    apps.follow_running(&[], &apps.turns.look());
    apps.write_upstreams().unwrap();
    assert_eq!(server.told().upstreams.into_keys().collect::<Vec<_>>(), [ASLEEP], "FULL alone is down");
    drop(turn);
    apps.follow_running(&[], &apps.turns.look());
    apps.write_upstreams().unwrap();
    assert!(server.told().upstreams.is_empty(), "nobody has its turn any more, and it is not listed");
}

/// "begins": no turn begins beside a look, and nobody has an app's turn between the look and the turn it hands on.
#[test]
fn no_turn_begins_beside_a_look_nor_before_the_one_it_hands_on() {
    let turns = &Turns::default();
    std::thread::scope(|scope| {
        let look = turns.look();
        let begins = [ASLEEP, FULL].map(|app| scope.spawn(move || drop(turns.of(app))));
        std::thread::sleep(Duration::from_millis(50));
        assert!(!begins.iter().any(std::thread::ScopedJoinHandle::is_finished), "beside the look");
        let handed = look.hand_on([ASLEEP.to_owned()].into());
        assert!(soon(|| begins[1].is_finished()), "the other app waited too");
        assert!(!begins[0].is_finished(), "in the turn that was handed on");
        drop(handed);
        assert!(soon(|| begins[0].is_finished()));
    });
}

/// An app that moves away has stopped here only once nobody has its turn: a wake that began before the move did may be
/// about to start it, and it would run on two servers.
#[test]
fn a_move_is_not_told_that_an_app_stopped_while_its_turn_is_taken() {
    let server = Server::running("agent-turns-move", &[ASLEEP]);
    let apps = &server.apps;
    apps.freeze(ASLEEP).unwrap();
    let let_go = json!({ "generation": 1, "in_flight": {}, "at": 1_000 });
    std::fs::write(server.data.path().join("load.json"), let_go.to_string()).unwrap();
    assert!(apps.read_load().is_some() && apps.stopped(ASLEEP));
    let waking = apps.turns.of(ASLEEP);
    assert!(!apps.stopped(ASLEEP), "it may be started yet");
    drop(waking);
    assert!(apps.stopped(ASLEEP));
}

/// "floor": the disk floor waits for the app's own start, and then the app is stopped for good.
#[test]
fn an_app_stopped_for_the_disk_while_it_is_started_never_runs_again() {
    for (how, before, _) in STARTS {
        let routed: &[&str] = if how == "launched" { &[] } else { &[SLOW] };
        let server = Server::running(&format!("agent-turns-floor-{how}"), routed);
        let (apps, runtime) = (&server.apps, &server.runtime);
        before(&server);
        runtime.all_listen_but(&[SLOW_WEB]);
        std::thread::scope(|scope| {
            let starting = scope.spawn(|| match how {
                "launched" => apps.launch(("prj_slow", "rev_1"), &web(), 1, crate::tests::LIVE, false, None),
                "woken" => apps.wake(SLOW),
                _ => apps.keep_routed_unless_busy().pop().map_or(Ok(()), Err),
            });
            let started = soon(|| server.runs(SLOW));
            let stopping = scope.spawn(|| apps.stop_for_disk(SLOW, "this server's disk is nearly full"));
            std::thread::sleep(Duration::from_millis(50));
            let waits = !stopping.is_finished();
            runtime.all_listen_but(&[]);
            assert_eq!((starting.join().unwrap(), stopping.join().unwrap()), (Ok(()), Ok(())), "{how}");
            assert!(started && waits, "{how}: {started} {waits}");
        });
        assert!(!server.runs(SLOW) && !server.told().upstreams.contains_key(SLOW), "{how}: it runs on");
        assert_eq!(apps.keep_routed(false), [""; 0]);
        apps.wake(SLOW).unwrap_err();
        assert!(!server.runs(SLOW) && !server.told().upstreams.contains_key(SLOW), "{how}: it runs again");
    }
}
