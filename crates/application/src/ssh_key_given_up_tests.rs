//! A turn's own steps (`TGiveUp`, `TSignIn`, `TErase` in `specs/tla/SshKeyGivenUp.tla`), beside a person's rotation,
//! revocation and removal at the same moment. When a key is due is the store's contract (`weft_testkit::ssh_installs`).

use std::sync::Mutex;

use weft_adapter_fakes::{FakeServers, ManualClock, MemoryActivity, MemoryServers, TestSealer, TestSshKeys};
use weft_domain::{ConnectionKey, SshTarget, TeamId, Timestamp};
use weft_ports::{InstallKeyStore, KeySeen, Ran, RemoteError, ServerStore, SshKeys};
use weft_testkit::block_on;
use weft_testkit::traced::traced;

use super::*;
use crate::ssh_key::{Revoked, Rotated, SshKey};

const HOST: &str = "203.0.113.10";
const OWN: &str = "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIOwnerKey owner@laptop";

struct World {
    store: MemoryServers,
    keys: TestSshKeys,
    sealer: TestSealer,
    servers: FakeServers,
    activity: MemoryActivity,
    clock: ManualClock,
    server: ServerId,
}

/// srv_1, reached as `deploy@203.0.113.10`, which lets in Weft's key and its owner's own; installed by the script, and
/// its agent has called with the server's own key.
fn world(keep_key: bool) -> World {
    let (store, keys, sealer) = (MemoryServers::default(), TestSshKeys::default(), TestSealer::default());
    let server = ServerId::parse("srv_1").unwrap();
    let pair = keys.generate("weft@srv_1");
    let sealed_key = sealer.seal(&pair.private, &ssh_key_context(&server));
    let connection = ServerConnection {
        id: server.clone(),
        team: TeamId::first(),
        target: SshTarget::parse(HOST, Some("deploy"), None).unwrap(),
        key: Some(ConnectionKey { public_key: pair.public.clone(), sealed_key }),
        host_key: None,
        keep_key,
        key_mark: 0,
        created_at: Timestamp::from_millis(5),
    };
    block_on(store.connect(connection, None)).unwrap().unwrap();
    block_on(store.admit(&server, &TeamId::first(), 7, "ed25519:07", None)).unwrap();
    block_on(store.own_key_used(&server, &TeamId::first(), Some("ed25519:07"), None)).unwrap();
    let servers = FakeServers::default();
    servers.add(HOST, |_command, _stdin| (0, Vec::new(), Vec::new()));
    servers.authorize(HOST, "deploy", OWN);
    servers.authorize(HOST, "deploy", &pair.public);
    let (activity, clock) = (MemoryActivity::default(), ManualClock::at(9));
    World { store, keys, sealer, servers, activity, clock, server }
}

impl World {
    /// The key Weft holds for srv_1 now.
    fn held(&self) -> Option<String> {
        let connection = block_on(self.store.connection(&TeamId::first(), &self.server)).unwrap();
        connection.unwrap().key.map(|key| key.public_key)
    }

    fn lines(&self) -> Vec<String> {
        self.servers.authorized(HOST, "deploy")
    }

    /// The team's log, oldest first: who, what, why.
    fn log(&self) -> Vec<(String, String, String)> {
        let mut entries = block_on(self.activity.recent(&TeamId::first(), 100)).unwrap();
        entries.reverse();
        entries.into_iter().map(|entry| (entry.by, entry.what, entry.why)).collect()
    }

    /// The entries that say the key was given up: why each was.
    fn given_up(&self) -> Vec<String> {
        let entries = self.log().into_iter().filter(|(_, what, _)| what == "gave up its SSH key to srv_1");
        entries.map(|(_, _, why)| why).collect()
    }

    fn over<'a, R>(
        &'a self,
        shell: &'a R,
    ) -> KeysGivenUp<'a, MemoryServers, TestSealer, R, MemoryActivity, ManualClock> {
        let Self { store, sealer, activity, clock, .. } = self;
        KeysGivenUp { installs: store, sealer, shell, activity, clock }
    }

    fn give_up(&self) -> bool {
        block_on(self.over(&self.servers).give_up(&self.server)).unwrap()
    }

    fn by_hand<'a, R>(
        &'a self,
        shell: &'a R,
    ) -> SshKey<'a, MemoryServers, TestSshKeys, TestSealer, R, impl Fn() -> u64 + Send + Sync> {
        SshKey { store: &self.store, keys: &self.keys, sealer: &self.sealer, shell, stamp: || 50 }
    }
}

const WHY: &str =
    "its agent has called in since the install; `weft servers rotate-key srv_1` makes a new one";

#[test]
fn a_key_that_is_due_is_forgotten_and_its_line_taken_off_and_the_team_told_once() {
    let world = world(false);
    assert_eq!(block_on(world.over(&world.servers).due()).unwrap(), std::slice::from_ref(&world.server));
    assert!(world.give_up());
    assert_eq!((world.held(), world.lines()), (None, vec![OWN.to_owned()]));
    let log = world.log();
    assert_eq!(log.len(), 3, "{log:?}");
    assert!(log.iter().all(|(by, _, _)| by == "weft"), "{log:?}");
    assert!(log[0].1.starts_with("began an SSH session on srv_1 to take the key"), "{log:?}");
    assert!(log[1].1.starts_with("ended an SSH session on srv_1 to take the key"), "{log:?}");
    assert_eq!((log[2].1.as_str(), log[2].2.as_str()), ("gave up its SSH key to srv_1", WHY));
    assert!(!world.give_up(), "once");
    assert_eq!((world.log(), world.servers.ran().len()), (log, 1));
}

/// Every connection from before this is one the store has as kept.
#[test]
fn a_key_that_is_kept_stays_as_that_of_a_server_connected_before() {
    let world = world(true);
    let held = world.held();
    assert!(block_on(world.over(&world.servers).due()).unwrap().is_empty());
    assert!(!world.give_up());
    assert_eq!((world.held(), world.lines().len()), (held, 2));
    assert!(world.log().is_empty() && world.servers.ran().is_empty());
}

#[test]
fn a_line_that_could_not_be_taken_off_is_named_with_why_and_not_tried_again() {
    let world = world(false);
    let line = world.held().unwrap();
    // Pinned, and then another machine at its address: that one is sent nothing.
    block_on(world.store.pin_host_key(&world.server, "ssh-ed25519 AAAAPinned")).unwrap();
    assert!(world.give_up());
    assert_eq!((world.held(), world.lines().len()), (None, 2));
    let said = world.given_up();
    assert!(said[0].starts_with(WHY) && said[0].contains("host key"), "{said:?}");
    let by_hand = format!("remove this line from ~/.ssh/authorized_keys there, if it is there: {line}");
    assert!(said[0].ends_with(&by_hand), "{said:?}");
    assert!(!world.give_up() && world.given_up().len() == 1 && world.servers.ran().is_empty());
}

#[test]
fn a_key_that_does_not_open_is_forgotten_and_its_line_named() {
    let world = world(false);
    let line = world.held().unwrap();
    let new = ConnectionKey { public_key: line.clone(), sealed_key: b"sealed under another".to_vec() };
    let team = TeamId::first();
    let swap = world.store.swap_key(&team, &world.server, KeySeen::Key(&line), Some(new));
    assert!(block_on(swap).unwrap());
    assert!(world.give_up());
    let said = world.given_up();
    assert!(said[0].contains("WEFT_SECRET_KEY") && said[0].ends_with(&line), "{said:?}");
    assert!(world.held().is_none() && world.servers.ran().is_empty());
}

/// Nobody asked, so nobody else would ever hear of it. With the log away no SSH session is opened either: the line stays.
#[test]
fn what_the_activity_log_does_not_take_is_in_the_control_planes_own() {
    let world = world(false);
    let line = world.held().unwrap();
    world.activity.refuse_for(&TeamId::first());
    let (gave_up, events) = traced(|| world.give_up());
    assert!(gave_up && world.held().is_none() && world.servers.ran().is_empty());
    let said: Vec<&str> = events.iter().filter(|e| e.level == "ERROR").map(|e| e.message()).collect();
    assert_eq!(said.len(), 1, "{events:?}");
    assert!(said[0].contains("weft gave up its SSH key to srv_1: its agent has called in"), "{said:?}");
    assert!(
        said[0].contains("the audit trail could not take the session") && said[0].ends_with(&line),
        "{said:?}"
    );
}

#[test]
fn a_revocation_or_a_removal_that_came_first_leaves_the_turn_nothing_to_do_or_say() {
    let revoked = world(false);
    let revoke = block_on(revoked.by_hand(&revoked.servers).revoke(&TeamId::first(), "srv_1"));
    assert_eq!(revoke, Ok(Revoked::Done));
    let removed = world(false);
    block_on(removed.store.disconnect(&TeamId::first(), &removed.server)).unwrap();
    for world in [revoked, removed] {
        let ran = world.servers.ran().len();
        assert!(!world.give_up());
        assert!(world.log().is_empty() && world.servers.ran().len() == ran);
    }
}

type Act<'a> = Box<dyn FnOnce() + Send + 'a>;

/// The server, where something else happens once, right before the command numbered `at` reaches it.
struct Meanwhile<'a> {
    servers: &'a FakeServers,
    at: Mutex<usize>,
    act: Mutex<Option<Act<'a>>>,
}

impl RemoteShell for Meanwhile<'_> {
    async fn run(
        &self,
        remote: &Remote<'_>,
        command: &str,
        stdin: &[u8],
        limit: Duration,
    ) -> Result<Ran, RemoteError> {
        let now = {
            let mut at = self.at.lock().unwrap();
            let now = *at == 0;
            *at = at.wrapping_sub(1);
            now
        };
        if let Some(act) = now.then(|| self.act.lock().unwrap().take()).flatten() {
            act();
        }
        self.servers.run(remote, command, stdin, limit).await
    }
}

/// A rotation's commands: adding its key, signing in with it (then it swaps old for new), taking the old one off.
#[test]
fn a_rotation_at_the_same_moment_ends_with_no_key_held_and_no_line_of_wefts() {
    for (before, stored_first) in [(0, false), (1, false), (2, true)] {
        let world = world(false);
        let act: Act<'_> = Box::new(|| assert!(world.give_up()));
        let shell = Meanwhile { servers: &world.servers, at: Mutex::new(before), act: Mutex::new(Some(act)) };
        let rotated = block_on(world.by_hand(&shell).rotate(&TeamId::first(), "srv_1"));
        match before {
            // The turn had taken the old key off before the rotation signed in with it.
            0 => assert!(matches!(rotated, Err(KeyError::OldKeyRefused { .. })), "{rotated:?}"),
            // It lost the swap to the turn, and took its own line off.
            1 => assert!(matches!(rotated, Err(KeyError::Changed(_))), "{rotated:?}"),
            // It had stored its key, which the turn gave up.
            _ => assert!(matches!(rotated, Ok(Rotated::Done { .. })), "{rotated:?}"),
        }
        assert_eq!(rotated.is_ok(), stored_first);
        assert_eq!((world.held(), world.lines()), (None, vec![OWN.to_owned()]), "before command {before}");
        assert_eq!(world.given_up(), [WHY], "told once, before command {before}");
        assert!(!world.give_up(), "nothing is left to give up");
    }
}

/// The turn has given the old key up and is about to sign in with it when a whole rotation runs: that one finds no key
/// and stores one for the owner to add, which no install has proven yet.
#[test]
fn a_rotation_between_the_giving_up_and_the_sign_in_makes_a_key_that_stays() {
    let world = world(false);
    let old = world.held().unwrap();
    let act: Act<'_> = Box::new(|| {
        let rotated = block_on(world.by_hand(&world.servers).rotate(&TeamId::first(), "srv_1"));
        assert!(matches!(rotated, Ok(Rotated::ToAdd { .. })), "{rotated:?}");
    });
    let shell = Meanwhile { servers: &world.servers, at: Mutex::new(0), act: Mutex::new(Some(act)) };
    assert!(block_on(world.over(&shell).give_up(&world.server)).unwrap());
    assert!(world.held().is_some_and(|new| new != old));
    assert_eq!(world.lines(), [OWN], "the turn took the old line off");
    assert!(!world.give_up(), "the new key waits for the next install");
}
