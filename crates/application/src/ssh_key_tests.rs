use std::time::Duration;

use weft_adapter_fakes::{FakeServers, ManualClock, MemoryServers, SequentialIds, TestSealer, TestSshKeys};
use weft_domain::{ServerConnection, TeamId};
use weft_ports::{KEY_EDIT_COMMAND, Ran};
use weft_testkit::block_on;

use super::*;
use crate::connect::Connect;

const HOST: &str = "203.0.113.10";
/// The install stamp a rotation is given.
const STAMP: u64 = 41;
const OWN: &str = "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIOwnerKey owner@laptop";

struct World {
    store: MemoryServers,
    keys: TestSshKeys,
    sealer: TestSealer,
    servers: FakeServers,
    connection: ServerConnection,
}

/// A server connected as `deploy@203.0.113.10` that lets in Weft's key and its owner's own.
fn world() -> World {
    let (store, keys, sealer) = (MemoryServers::default(), TestSshKeys::default(), TestSealer::default());
    let (ids, clock) = (SequentialIds::default(), ManualClock::at(5));
    let connect = Connect { store: &store, keys: &keys, sealer: &sealer, ids: &ids, clock: &clock };
    let connection =
        block_on(connect.connect(&TeamId::first(), None, HOST, Some("deploy"), None, true)).unwrap();
    let servers = FakeServers::default();
    servers.add(HOST, |_command, _stdin| (0, Vec::new(), Vec::new()));
    servers.authorize(HOST, "deploy", OWN);
    servers.authorize(HOST, "deploy", &public(&connection));
    World { store, keys, sealer, servers, connection }
}

fn public(connection: &ServerConnection) -> String {
    connection.key.as_ref().unwrap().public_key.clone()
}

/// The key Weft holds for the server now.
fn held(world: &World) -> Option<String> {
    let connection =
        block_on(world.store.connection(&TeamId::first(), &world.connection.id)).unwrap().unwrap();
    connection.key.map(|key| key.public_key)
}

fn lines(world: &World) -> Vec<String> {
    world.servers.authorized(HOST, "deploy")
}

fn ssh_key<'a, R: RemoteShell>(
    world: &'a World,
    shell: &'a R,
) -> SshKey<'a, MemoryServers, TestSshKeys, TestSealer, R, impl Fn() -> u64 + Send + Sync + 'a> {
    let stamp = || {
        assert_eq!(
            held(world),
            None,
            "a stamp is asked for once no key is seen held, and before one is stored"
        );
        STAMP
    };
    SshKey { store: &world.store, keys: &world.keys, sealer: &world.sealer, shell, stamp }
}

fn rotate(world: &World) -> Result<Rotated, KeyError> {
    block_on(ssh_key(world, &world.servers).rotate(&TeamId::first(), world.connection.id.as_str()))
}

fn revoke(world: &World) -> Result<Revoked, KeyError> {
    block_on(ssh_key(world, &world.servers).revoke(&TeamId::first(), world.connection.id.as_str()))
}

/// Whether the server lets in the key Weft holds now.
fn opens(world: &World) -> bool {
    let connection =
        block_on(world.store.connection(&TeamId::first(), &world.connection.id)).unwrap().unwrap();
    let key = connection.key.unwrap();
    let private = world.sealer.open(&key.sealed_key, &ssh_key_context(&world.connection.id)).unwrap();
    let remote = Remote { target: &connection.target, credential: Credential::Key(&private), host_key: None };
    block_on(world.servers.run(&remote, "true", b"", Duration::from_secs(5))).is_ok()
}

#[test]
fn rotating_puts_the_new_key_on_and_takes_the_old_one_off_keeping_the_owners() {
    let world = world();
    let old = public(&world.connection);
    let Ok(Rotated::Done { public_key }) = rotate(&world) else { panic!("not rotated") };
    assert_ne!(public_key, old);
    assert!(public_key.ends_with(&format!("weft@{}", world.connection.id)));
    assert_eq!(held(&world), Some(public_key.clone()));
    assert_eq!(lines(&world), [OWN.to_owned(), public_key]);
    assert!(opens(&world), "the server lets in the key Weft holds");
    let pinned = block_on(world.store.connection(&TeamId::first(), &world.connection.id)).unwrap().unwrap();
    assert!(pinned.host_key.is_some(), "the server's own key is kept from the first contact");
}

#[test]
fn a_key_the_server_no_longer_lets_in_is_not_rotated_and_weft_keeps_it() {
    let world = world();
    let old = public(&world.connection);
    world.servers.unauthorize(HOST, "deploy", &old);
    let refused = rotate(&world);
    assert!(matches!(refused, Err(KeyError::OldKeyRefused { .. })), "{refused:?}");
    assert!(refused.unwrap_err().to_string().contains("weft servers revoke-key srv_"));
    assert_eq!(held(&world), Some(old));
    assert_eq!(lines(&world), [OWN]);
}

/// A server whose sshd reads another file than the one Weft writes: the line is written and never honoured.
struct Ignores(FakeServers);

impl RemoteShell for Ignores {
    async fn run(
        &self,
        remote: &Remote<'_>,
        command: &str,
        stdin: &[u8],
        limit: Duration,
    ) -> Result<Ran, RemoteError> {
        let ran = self.0.run(remote, command, stdin, limit).await?;
        if command == KEY_EDIT_COMMAND
            && let Some(KeyEdit::Add(line)) = KeyEdit::read(stdin)
        {
            self.0.unauthorize(&remote.target.host, &remote.target.user, line);
        }
        Ok(ran)
    }
}

#[test]
fn a_server_that_does_not_honour_the_new_key_keeps_the_old_one() {
    let world = world();
    let old = public(&world.connection);
    let shell = Ignores(world.servers.clone());
    let refused = block_on(ssh_key(&world, &shell).rotate(&TeamId::first(), world.connection.id.as_str()));
    assert!(matches!(refused, Err(KeyError::NewKeyRefused { .. })), "{refused:?}");
    assert_eq!(held(&world), Some(old.clone()));
    assert_eq!(lines(&world), [OWN.to_owned(), old]);
    assert!(opens(&world));
}

/// Another rotation, or a revocation, swaps the key while this rotation signs in with its new one.
struct Overtaken<'a> {
    servers: FakeServers,
    store: &'a MemoryServers,
    connection: &'a ServerConnection,
}

impl RemoteShell for Overtaken<'_> {
    async fn run(
        &self,
        remote: &Remote<'_>,
        command: &str,
        stdin: &[u8],
        limit: Duration,
    ) -> Result<Ran, RemoteError> {
        if command == "true" {
            let (team, id) = (TeamId::first(), &self.connection.id);
            assert!(
                self.store.swap_key(&team, id, KeySeen::Key(&public(self.connection)), None).await.unwrap()
            );
        }
        self.servers.run(remote, command, stdin, limit).await
    }
}

#[test]
fn a_rotation_that_loses_the_swap_takes_its_own_key_off_and_says_so() {
    let world = world();
    let old = public(&world.connection);
    let shell =
        Overtaken { servers: world.servers.clone(), store: &world.store, connection: &world.connection };
    let lost = block_on(ssh_key(&world, &shell).rotate(&TeamId::first(), world.connection.id.as_str()));
    assert!(matches!(lost, Err(KeyError::Changed(_))), "{lost:?}");
    assert_eq!(held(&world), None, "the other one's swap stands");
    assert_eq!(
        lines(&world),
        [OWN.to_owned(), old],
        "its own key is off; the old one is the winner's to take"
    );
}

#[test]
fn revoking_forgets_the_key_then_takes_it_off_the_server() {
    let world = world();
    assert_eq!(revoke(&world), Ok(Revoked::Done));
    assert_eq!(held(&world), None);
    assert_eq!(lines(&world), [OWN]);
    assert_eq!(revoke(&world), Ok(Revoked::NoneHeld));
}

#[test]
fn a_server_weft_cannot_reach_has_its_key_forgotten_all_the_same() {
    let world = world();
    let old = public(&world.connection);
    rotate(&world).unwrap();
    let now = held(&world).unwrap();
    world.servers.rekey(HOST).unwrap();
    let Ok(Revoked::Left { line, why }) = revoke(&world) else { panic!("not forgotten") };
    assert_eq!(line, now);
    assert!(why.contains("host key"), "{why}");
    assert_eq!(held(&world), None);
    assert!(!lines(&world).contains(&old));
}

#[test]
fn rotating_a_revoked_key_makes_one_for_the_owner_to_add() {
    let world = world();
    revoke(&world).unwrap();
    let Ok(Rotated::ToAdd { public_key }) = rotate(&world) else { panic!("no key made") };
    assert_eq!(held(&world), Some(public_key));
    let made = block_on(world.store.connection(&TeamId::first(), &world.connection.id)).unwrap().unwrap();
    assert_eq!((made.keep_key, made.key_mark), (false, STAMP), "only installs made after it count");
    assert_eq!(lines(&world), [OWN], "nothing reaches the server until its owner adds it");
}

#[test]
fn another_teams_server_is_not_found() {
    let world = world();
    let theirs = TeamId::parse("team_other").unwrap();
    let id = world.connection.id.as_str();
    let rotated = block_on(ssh_key(&world, &world.servers).rotate(&theirs, id));
    assert!(matches!(rotated, Err(KeyError::Connect(ConnectError::NotFound(_)))), "{rotated:?}");
    let revoked = block_on(ssh_key(&world, &world.servers).revoke(&theirs, id));
    assert!(matches!(revoked, Err(KeyError::Connect(ConnectError::NotFound(_)))), "{revoked:?}");
    assert!(world.servers.ran().is_empty());
}
