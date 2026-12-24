//! An install over SSH as it is written down, held to `specs/tla/SshKeyGivenUp.tla` in the order of its steps: `Begin`
//! before the first `ISignIn` and only while the key it read (`ILoad`) is held, `IEnd` after the last.

use std::sync::Mutex;

use weft_adapter_fakes::{FakeServers, ManualClock, MemoryServers, TestSealer, TestSshKeys};
use weft_domain::connect::INSTALL_RUNS_AT_MOST;
use weft_domain::{ConnectionKey, Timestamp};
use weft_ports::{KEY_EDIT_COMMAND, KeySeen, Ran, ServerStoreError, SshKeys};
use weft_testkit::block_on;
use weft_testkit::traced::traced;

use super::tests::{UBUNTU, World, commands, revoke, world};
use super::*;

const HOST: &str = "203.0.113.10";

/// What was written down of an install, and how many commands the server had been sent by then.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Wrote {
    Began { stamp: u64, key: String, keep: bool, at: Timestamp, sent: usize },
    Ended { stamp: u64, worked: bool, sent: usize },
}

type Change = Box<dyn FnOnce(&World) + Send>;

/// The world's store of installs, watched: `meanwhile` happens once, right before an install begins, and a store that is
/// `down` for the beginnings or the ends takes none of them.
struct Watched<'a> {
    world: &'a World,
    wrote: Mutex<Vec<Wrote>>,
    meanwhile: Mutex<Option<Change>>,
    down: (bool, bool),
    /// Whether its installs say to keep the key.
    keep: bool,
}

impl<'a> Watched<'a> {
    fn new(world: &'a World) -> Self {
        Self {
            world,
            wrote: Mutex::default(),
            meanwhile: Mutex::default(),
            down: (false, false),
            keep: false,
        }
    }

    fn meanwhile(world: &'a World, change: impl FnOnce(&World) + Send + 'static) -> Self {
        Self { meanwhile: Mutex::new(Some(Box::new(change))), ..Self::new(world) }
    }

    fn install_with(&self, password: Option<&str>) -> Result<Installed, InstallError> {
        let World { store, sealer, servers, clock, .. } = self.world;
        let install = Install { store, installs: self, sealer, shell: servers, clock };
        block_on(install.install(
            self.world.connection.id.as_str(),
            &self.world.release(),
            password,
            self.keep,
        ))
    }

    fn install(&self) -> Result<Installed, InstallError> {
        self.install_with(None)
    }

    fn wrote(&self) -> Vec<Wrote> {
        self.wrote.lock().unwrap().clone()
    }

    fn sent(&self) -> usize {
        self.world.servers.ran().len()
    }
}

fn unreachable_store() -> ServerStoreError {
    ServerStoreError::Unavailable("the database does not answer".to_owned())
}

impl SshInstallStore for Watched<'_> {
    async fn begin_install(&self, install: InstallBegun<'_>) -> Result<bool, ServerStoreError> {
        if let Some(change) = self.meanwhile.lock().unwrap().take() {
            change(self.world);
        }
        if self.down.0 {
            return Err(unreachable_store());
        }
        let began = self.world.store.begin_install(install).await?;
        if began {
            let InstallBegun { stamp, public_key, keep_key: keep, at, .. } = install;
            let began = Wrote::Began { stamp, key: public_key.to_owned(), keep, at, sent: self.sent() };
            self.wrote.lock().unwrap().push(began);
        }
        Ok(began)
    }

    async fn end_install(&self, server: &ServerId, stamp: u64, worked: bool) -> Result<(), ServerStoreError> {
        if self.down.1 {
            return Err(unreachable_store());
        }
        self.wrote.lock().unwrap().push(Wrote::Ended { stamp, worked, sent: self.sent() });
        self.world.store.end_install(server, stamp, worked).await
    }

    async fn keys_due(&self, now: Timestamp) -> Result<Vec<ServerId>, ServerStoreError> {
        self.world.store.keys_due(now).await
    }

    async fn give_up_key(
        &self,
        server: &ServerId,
        now: Timestamp,
    ) -> Result<Option<ServerConnection>, ServerStoreError> {
        self.world.store.give_up_key(server, now).await
    }
}

fn held(world: &World) -> String {
    world.connection.key.as_ref().unwrap().public_key.clone()
}

/// What an install of `world` that is the first writes as it begins.
fn began(world: &World) -> Wrote {
    Wrote::Began { stamp: 1, key: held(world), keep: false, at: world.clock.now(), sent: 0 }
}

/// Puts a new key in the place of the one held, as a rotation does.
fn swap_key(world: &World) {
    let pair = TestSshKeys::default().generate("weft@another");
    let sealed_key = world.sealer.seal(&pair.private, &ssh_key_context(&world.connection.id));
    let new = ConnectionKey { public_key: format!("{} again", pair.public), sealed_key };
    let (team, seen) = (TeamId::first(), held(world));
    let swap = world.store.swap_key(&team, &world.connection.id, KeySeen::Key(&seen), Some(new));
    assert!(block_on(swap).unwrap());
}

/// So a turn that gives keys up while the install runs, or after one that failed, finds the choice there.
#[test]
fn a_choice_to_keep_the_key_is_written_down_as_the_install_begins() {
    for script in [0, 22] {
        let world = world(UBUNTU, (script, "what the script said"));
        let watched = Watched { keep: true, ..Watched::new(&world) };
        assert_eq!(watched.install().is_ok(), script == 0);
        let began = Wrote::Began { stamp: 1, key: held(&world), keep: true, at: world.clock.now(), sent: 0 };
        assert_eq!(watched.wrote().first(), Some(&began));
    }
}

#[test]
fn an_install_is_written_down_before_its_first_sign_in_and_after_its_last() {
    let world = world(UBUNTU, (0, "Weft is installed"));
    let watched = Watched::new(&world);
    watched.install().unwrap();
    assert_eq!(watched.wrote(), [began(&world), Wrote::Ended { stamp: 1, worked: true, sent: 2 }]);
    let script = String::from_utf8(world.servers.ran()[1].stdin.clone()).unwrap();
    let key = script.lines().find_map(|line| line.strip_prefix("WEFT_AGENT_TOKEN=")).unwrap();
    let named = crate::ServerKeys { auth: test_release().keys }.check_install(key).unwrap();
    assert_eq!(named.stamp, 1, "the stamp written down is the one in the script");
}

#[test]
fn an_install_with_a_one_time_password_is_written_down_before_the_password_is_used() {
    let world = world(UBUNTU, (0, "Weft is installed"));
    world.servers.unauthorize(HOST, "deploy", &held(&world));
    world.servers.set_password(HOST, "deploy", "one-time-secret");
    let watched = Watched::new(&world);
    let (installed, events) = traced(|| watched.install_with(Some("one-time-secret")));
    installed.unwrap();
    assert_eq!(watched.wrote(), [began(&world), Wrote::Ended { stamp: 1, worked: true, sent: 3 }]);
    assert_eq!(commands(&world)[0], KEY_EDIT_COMMAND);
    assert!(!format!("{:?}{events:?}", watched.wrote()).contains("one-time-secret"));
}

#[test]
fn an_install_that_does_not_work_is_written_down_as_failed_however_it_ends() {
    const CENTOS: &str =
        "x86_64\n--- os-release\nID=centos\nVERSION_ID=\"7\"\n--- weft\nsystemd=yes\nroot=no\n";
    type Breaks = fn(&World);
    let ends: [(&str, &'static str, u32, Option<&str>, Breaks); 7] = [
        ("cannot run Weft", CENTOS, 0, None, |_| {}),
        ("refuses the key", UBUNTU, 0, None, |w| w.servers.unauthorize(HOST, "deploy", &held(w))),
        ("refuses the password", UBUNTU, 0, Some("guessed-wrong"), |_| {}),
        ("another host key", UBUNTU, 0, None, |w| {
            block_on(w.store.pin_host_key(&w.connection.id, "ssh-ed25519 AAAAseenBefore")).unwrap();
        }),
        ("the script stops", UBUNTU, 22, None, |_| {}),
        ("the script runs on", UBUNTU, 0, None, |w| w.servers.outlasting(HOST, INSTALL_COMMAND)),
        ("the check runs on", UBUNTU, 0, None, |w| w.servers.outlasting(HOST, FACTS_COMMAND)),
    ];
    for (how, facts, status, password, breaks) in ends {
        let world = world(facts, (status, "said"));
        breaks(&world);
        let watched = Watched::new(&world);
        let refused = watched.install_with(password);
        assert!(refused.is_err(), "{how}: {refused:?}");
        let sent = commands(&world).len();
        assert_eq!(watched.wrote(), [began(&world), Wrote::Ended { stamp: 1, worked: false, sent }], "{how}");
    }
}

#[test]
fn an_install_whose_key_is_no_longer_held_sends_nothing_and_says_why() {
    let sends_nothing = |change: fn(&World)| {
        let world = world(UBUNTU, (0, "Weft is installed"));
        world.servers.set_password(HOST, "deploy", "one-time-secret");
        let watched = Watched::meanwhile(&world, change);
        let refused = watched.install_with(Some("one-time-secret")).unwrap_err();
        assert!(commands(&world).is_empty(), "nothing was sent: {refused}");
        assert_eq!(world.servers.authorized(HOST, "deploy"), [held(&world)], "nor the key added");
        assert_eq!(watched.wrote(), [], "an install that never began has no end");
        refused
    };
    let revoked = sends_nothing(revoke);
    assert!(matches!(revoked, InstallError::NoKey(_)), "{revoked:?}");
    assert!(revoked.to_string().contains("weft servers rotate-key srv_"), "{revoked}");
    let changed = sends_nothing(swap_key);
    assert!(matches!(changed, InstallError::KeyChanged(_)), "{changed:?}");
    assert!(changed.to_string().contains("was changed") && changed.to_string().contains("try again"));
    let removed = sends_nothing(|world| {
        block_on(world.store.disconnect(&TeamId::first(), &world.connection.id)).unwrap();
    });
    assert!(matches!(removed, InstallError::Connect(ConnectError::NotFound(_))), "{removed:?}");
}

#[test]
fn an_install_the_store_cannot_write_down_sends_nothing() {
    let world = world(UBUNTU, (0, "Weft is installed"));
    world.servers.set_password(HOST, "deploy", "one-time-secret");
    let watched = Watched { down: (true, false), ..Watched::new(&world) };
    let refused = watched.install_with(Some("one-time-secret"));
    assert!(matches!(refused, Err(InstallError::Connect(ConnectError::Unavailable(_)))), "{refused:?}");
    assert!(commands(&world).is_empty(), "no password sign-in either");
}

#[test]
fn an_install_whose_end_the_store_cannot_take_answers_as_it_ended_and_the_log_says_so() {
    for (status, worked) in [(0, "true"), (22, "false")] {
        let world = world(UBUNTU, (status, "what the script said"));
        let watched = Watched { down: (false, true), ..Watched::new(&world) };
        let (ended, events) = traced(|| watched.install());
        match ended {
            Ok(installed) => assert_eq!((status, installed.log.as_str()), (0, "what the script said")),
            Err(error) => {
                assert!(matches!(error, InstallError::ScriptFailed { status: Some(22), .. }), "{error:?}");
            }
        }
        let [warned] = events.as_slice() else { panic!("one line: {events:?}") };
        assert_eq!(warned.level, "WARN");
        assert!(warned.message().contains("ended was not written down"), "{warned:?}");
        let field = |name: &str| warned.fields.get(name).map(String::as_str);
        assert_eq!(field("server"), Some(world.connection.id.as_str()));
        assert_eq!((field("stamp"), field("worked")), (Some("1"), Some(worked)));
        assert_eq!(field("error"), Some(unreachable_store().to_string().as_str()));
    }
}

/// A shell that has another install of the server run from beginning to end while the first one's script runs.
struct During<'a> {
    first: &'a World,
    second: Install<'a, MemoryServers, Watched<'a>, TestSealer, FakeServers, ManualClock>,
}

impl RemoteShell for During<'_> {
    async fn run(
        &self,
        on: &Remote<'_>,
        command: &str,
        stdin: &[u8],
        limit: Duration,
    ) -> Result<Ran, RemoteError> {
        if command == INSTALL_COMMAND {
            let server = self.first.connection.id.as_str();
            self.second
                .install(server, &self.first.release(), None, false)
                .await
                .expect("the second install");
        }
        self.first.servers.run(on, command, stdin, limit).await
    }
}

#[test]
fn two_installs_at_once_both_run_each_written_down_by_its_own_stamp() {
    let world = world(UBUNTU, (0, "Weft is installed"));
    let watched = Watched::new(&world);
    let World { store, sealer, servers, clock, .. } = &world;
    let second = Install { store, installs: &watched, sealer, shell: servers, clock };
    let during = During { first: &world, second };
    let first = Install { store, installs: &watched, sealer, shell: &during, clock };
    block_on(first.install(world.connection.id.as_str(), &world.release(), None, false)).unwrap();
    let ends =
        [Wrote::Ended { stamp: 2, worked: true, sent: 3 }, Wrote::Ended { stamp: 1, worked: true, sent: 4 }];
    let second = Wrote::Began { stamp: 2, key: held(&world), keep: false, at: world.clock.now(), sent: 1 };
    assert_eq!(watched.wrote(), [vec![began(&world), second], ends.to_vec()].concat());
}

/// With a one-time password an install signs in three times: twice to ask little, and for the script.
#[test]
fn an_install_counts_as_running_for_longer_than_all_its_limits_together() {
    let longest = FACTS_LIMIT + FACTS_LIMIT + INSTALL_LIMIT;
    assert!(INSTALL_RUNS_AT_MOST > longest, "{INSTALL_RUNS_AT_MOST:?} against {longest:?}");
}
