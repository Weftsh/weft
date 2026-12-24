use weft_adapter_fakes::{
    FakeServers, ManualClock, MemoryActivity, MemoryServers, SequentialIds, TestSealer, TestSshKeys,
};
use weft_domain::{ServerConnection, TeamId};
use weft_ports::{ActivityStoreError, MOST_SAID};
use weft_testkit::block_on;

use super::*;
use crate::connect::Connect;
use crate::server_install::{Install, InstallError, test_release};
use crate::ssh_key::SshKey;

const HOST: &str = "203.0.113.10";
const UBUNTU: &str = "x86_64\n--- os-release\nPRETTY_NAME=\"Ubuntu 24.04.1 LTS\"\nVERSION_ID=\"24.04\"\nID=ubuntu\n\
--- weft\nsystemd=yes\nsystemd 255 (255.4-1ubuntu8.18)\n+PAM +AUDIT +SELINUX\nroot=root\nMemTotal:        2014340 kB\n";

struct World {
    store: MemoryServers,
    keys: TestSshKeys,
    sealer: TestSealer,
    servers: FakeServers,
    activity: MemoryActivity,
    clock: ManualClock,
    team: TeamId,
    connection: ServerConnection,
}

/// A server connected as `deploy@203.0.113.10`, running Ubuntu; Weft's key is let in when `keyed`.
fn world(keyed: bool) -> World {
    let (store, keys, sealer) = (MemoryServers::default(), TestSshKeys::default(), TestSealer::default());
    let (ids, clock) = (SequentialIds::default(), ManualClock::at(5));
    let connect = Connect { store: &store, keys: &keys, sealer: &sealer, ids: &ids, clock: &clock };
    let connection =
        block_on(connect.connect(&TeamId::first(), None, HOST, Some("deploy"), None, true)).unwrap();
    let servers = FakeServers::default();
    servers.add(HOST, |command, _stdin| {
        let said = if command == FACTS_COMMAND { UBUNTU } else { "done" };
        (0, said.as_bytes().to_vec(), Vec::new())
    });
    if keyed {
        servers.authorize(HOST, "deploy", &connection.key.as_ref().unwrap().public_key);
    }
    let activity = MemoryActivity::default();
    World { store, keys, sealer, servers, activity, clock, team: TeamId::first(), connection }
}

fn audited<'a, A: ActivityStore>(
    world: &'a World,
    activity: &'a A,
) -> Audited<'a, FakeServers, A, ManualClock> {
    Audited {
        shell: &world.servers,
        activity,
        clock: &world.clock,
        team: &world.team,
        server: world.connection.id.as_str(),
        by: "octocat",
        asked: "installing Weft",
    }
}

fn install(world: &World, password: Option<&str>) -> Result<crate::Installed, InstallError> {
    let shell = audited(world, &world.activity);
    let install = Install {
        store: &world.store,
        installs: &world.store,
        sealer: &world.sealer,
        shell: &shell,
        clock: &world.clock,
    };
    block_on(install.install(world.connection.id.as_str(), &test_release(), password, false))
}

/// The team's log, oldest first.
fn log(world: &World) -> Vec<Activity> {
    let mut entries = block_on(world.activity.recent(&TeamId::first(), 100)).unwrap();
    entries.reverse();
    entries
}

fn said(world: &World) -> Vec<String> {
    log(world).into_iter().map(|entry| entry.what).collect()
}

#[test]
fn writes_each_session_of_an_install_down_as_it_begins_and_as_it_ends() {
    let world = world(true);
    install(&world, None).unwrap();
    let id = world.connection.id.as_str();
    assert_eq!(
        said(&world),
        [
            format!(
                "began an SSH session on {id} to read what the server runs, as deploy@{HOST}:22 with Weft's key"
            ),
            format!("ended an SSH session on {id} to read what the server runs: it exited 0"),
            format!(
                "began an SSH session on {id} to run Weft's install script, as deploy@{HOST}:22 with Weft's key"
            ),
            format!("ended an SSH session on {id} to run Weft's install script: it exited 0"),
        ]
    );
    for entry in log(&world) {
        assert_eq!((&entry.team, entry.by.as_str(), entry.done), (&TeamId::first(), "octocat", true));
        assert!(entry.names(id), "Diagnose finds it under the server: {}", entry.what);
    }
    assert_eq!(log(&world)[0].why, "while installing Weft");
}

#[test]
fn never_writes_down_what_the_session_hands_the_server() {
    let world = world(true);
    install(&world, None).unwrap();
    let script = String::from_utf8(world.servers.ran()[1].stdin.clone()).unwrap();
    let token = script.lines().find_map(|line| line.strip_prefix("WEFT_AGENT_TOKEN=")).unwrap();
    assert!(token.len() > 16);
    for entry in log(&world) {
        assert!(!entry.what.contains(token) && !entry.why.contains(token), "{entry:?}");
    }
}

#[test]
fn says_a_one_time_password_was_used_and_never_writes_it() {
    let world = world(false);
    world.servers.set_password(HOST, "deploy", "hunter2-once");
    install(&world, Some("hunter2-once")).unwrap();
    let first = &log(&world)[0];
    assert!(first.what.contains("to add the key ssh-ed25519 …"), "{}", first.what);
    assert!(
        first
            .what
            .ends_with("to deploy's authorized_keys, as deploy@203.0.113.10:22 with a one-time password")
    );
    for entry in log(&world) {
        assert!(!entry.what.contains("hunter2") && !entry.why.contains("hunter2"), "{entry:?}");
    }
}

#[test]
fn writes_down_a_session_the_server_refused_with_why() {
    let world = world(false);
    install(&world, None).unwrap_err();
    let entries = log(&world);
    assert_eq!(entries.len(), 2, "{entries:?}");
    assert!(entries[1].what.contains("did not accept Weft's key"), "{}", entries[1].what);
    assert!(!entries[1].done);
}

struct Refusing;

impl ActivityStore for Refusing {
    async fn record(&self, _entry: Activity) -> Result<(), ActivityStoreError> {
        Err(ActivityStoreError::Unavailable("the database is down".to_owned()))
    }
    async fn recent(&self, _team: &TeamId, _limit: usize) -> Result<Vec<Activity>, ActivityStoreError> {
        Ok(Vec::new())
    }
    async fn recent_done_and_not(
        &self,
        _team: &TeamId,
        _limit: usize,
    ) -> Result<Vec<Activity>, ActivityStoreError> {
        Ok(Vec::new())
    }
    async fn recent_by(
        &self,
        _team: &TeamId,
        _by: &str,
        _limit: usize,
    ) -> Result<Vec<Activity>, ActivityStoreError> {
        Ok(Vec::new())
    }
}

#[test]
fn opens_no_session_the_trail_cannot_take() {
    let world = world(true);
    let shell = audited(&world, &Refusing);
    let install = Install {
        store: &world.store,
        installs: &world.store,
        sealer: &world.sealer,
        shell: &shell,
        clock: &world.clock,
    };
    let error =
        block_on(install.install(world.connection.id.as_str(), &test_release(), None, false)).unwrap_err();
    assert!(error.to_string().contains("the audit trail could not take the session"), "{error}");
    assert!(world.servers.ran().is_empty(), "nothing reached the server");
}

#[test]
fn writes_down_each_key_a_rotation_adds_and_takes_away() {
    let world = world(true);
    let shell = Audited { asked: "rotating Weft's SSH key", ..audited(&world, &world.activity) };
    let ssh_key =
        SshKey { store: &world.store, keys: &world.keys, sealer: &world.sealer, shell: &shell, stamp: || 1 };
    block_on(ssh_key.rotate(&TeamId::first(), world.connection.id.as_str())).unwrap();
    let began: Vec<String> = said(&world).into_iter().filter(|what| what.starts_with("began")).collect();
    assert_eq!(began.len(), 3, "{began:?}");
    assert!(began[0].contains("to add the key ssh-ed25519 …"), "{}", began[0]);
    assert!(began[1].contains("to check that Weft's new key signs in"), "{}", began[1]);
    assert!(began[2].contains("to take the key ssh-ed25519 …"), "{}", began[2]);
    assert!(began[2].contains("out of deploy's authorized_keys"), "{}", began[2]);
    assert_ne!(short_of(&began[0]), short_of(&began[2]), "the new key and the old are told apart");
}

/// The key a sentence names: its type and the end of it.
fn short_of(what: &str) -> String {
    let named = what.split("the key ").nth(1).unwrap();
    named.split(' ').take(2).collect::<Vec<_>>().join(" ")
}

#[test]
fn says_how_a_session_that_went_wrong_ended() {
    let ran = |status| Ok(Ran { host_key: String::new(), status, stdout: Vec::new(), stderr: Vec::new() });
    assert_eq!(ended(&ran(Some(3))), ("it exited 3".to_owned(), false));
    assert!(!ended(&ran(None)).1);
    let timed_out = ended(&Err(RemoteError::TimedOut { seconds: 600, said: b"WEFT_AGENT_TOKEN=x".to_vec() }));
    assert_eq!(timed_out.0, "it was still running after 600 seconds, and Weft stopped waiting");
}

#[test]
fn names_a_command_weft_does_not_know_by_its_first_line_cut_short() {
    let long = format!("echo {}\nsecond line", "a".repeat(200));
    let named = purpose(&long, b"", "root");
    assert!(named.starts_with("to run `echo aaa") && named.ends_with("…`"), "{named}");
    assert!(!named.contains("second line"));
}

#[test]
fn puts_an_ipv6_address_in_brackets() {
    let target = SshTarget::parse("2001:db8::1", Some("root"), Some("2222")).unwrap();
    assert_eq!(signed_in_as(&target), "root@[2001:db8::1]:2222");
}

/// Has the server write the script it is handed back out, as `bash -x` would the line with its key, and then `END`:
/// the last of what is kept when `floods`, which says more than that after it.
fn writes_its_script_back(world: &World, floods: bool, status: u32) {
    world.servers.add(HOST, move |command, stdin| {
        if command == FACTS_COMMAND {
            return (0, UBUNTU.as_bytes().to_vec(), Vec::new());
        }
        let script = String::from_utf8_lossy(stdin);
        let traced = script.lines().find(|line| line.starts_with("WEFT_AGENT_TOKEN=")).unwrap();
        let told = format!("{script}\n+ {traced}\n{END}");
        let before = if floods { MOST_SAID - told.len() } else { 0 };
        let after = if floods { "y\n".repeat(MOST_SAID) } else { String::new() };
        (status, format!("{}{told}{after}", "\n".repeat(before)).into_bytes(), Vec::new())
    });
    world.servers.authorize(HOST, "deploy", &world.connection.key.as_ref().unwrap().public_key);
}

/// An install that ends by itself has the same log to show, whether it worked or not.
#[test]
fn an_install_that_ends_shows_its_key_nowhere_either() {
    for status in [0, 100] {
        let world = world(true);
        writes_its_script_back(&world, false, status);
        let told = match install(&world, None) {
            Ok(installed) => installed.log,
            Err(failed) => failed.to_string(),
        };
        assert!(told.contains("+ WEFT_AGENT_TOKEN=[redacted]\n") && told.ends_with(END), "{told}");
        assert!(!told.contains("WEFT_AGENT_TOKEN=wse1."), "{told}");
    }
}

const END: &str = "E: Could not get lock /var/lib/dpkg/lock-frontend";

#[test]
fn an_install_cut_short_shows_how_it_ended_and_its_key_nowhere() {
    let too_much = format!("said more than {MOST_SAID} bytes");
    for (floods, why) in [(false, "still running after 600 seconds"), (true, too_much.as_str())] {
        let world = world(true);
        writes_its_script_back(&world, floods, 0);
        world.servers.outlasting(HOST, INSTALL_COMMAND);
        let told = install(&world, None).unwrap_err().to_string();
        assert!(told.contains(why) && told.ends_with(END), "{told}");
        assert!(told.contains("+ WEFT_AGENT_TOKEN=[redacted]\n"), "{told}");
        let script = String::from_utf8(world.servers.ran()[1].stdin.clone()).unwrap();
        let key = script.lines().find_map(|line| line.strip_prefix("WEFT_AGENT_TOKEN=")).unwrap();
        assert!(!told.contains(key), "{told}");
        for entry in log(&world) {
            let written = format!("{} {}", entry.what, entry.why);
            assert!(!written.contains(key) && !written.contains(END), "{written}");
        }
        assert!(log(&world).last().unwrap().what.contains(why), "the log says why it ended");
    }
}

/// Whether it ran out of time, failed or worked: its output ends inside the key, and its errors come after.
#[test]
fn an_install_whose_output_ends_inside_its_key_shows_none_of_it() {
    for (outlasts, status) in [(true, 0), (false, 100), (false, 0)] {
        let world = world(true);
        world.servers.add(HOST, move |command, stdin| {
            if command == FACTS_COMMAND {
                return (0, UBUNTU.as_bytes().to_vec(), Vec::new());
            }
            let script = String::from_utf8_lossy(stdin);
            let line = script.lines().find(|line| line.starts_with("WEFT_AGENT_TOKEN=")).unwrap();
            (status, format!("+ {}", &line[..line.len() - 1]).into_bytes(), END.as_bytes().to_vec())
        });
        world.servers.authorize(HOST, "deploy", &world.connection.key.as_ref().unwrap().public_key);
        if outlasts {
            world.servers.outlasting(HOST, INSTALL_COMMAND);
        }
        let told = match install(&world, None) {
            Ok(installed) => installed.log,
            Err(failed) => failed.to_string(),
        };
        assert!(told.ends_with(&format!("+ WEFT_AGENT_TOKEN=[redacted]{END}")), "{told}");
    }
}
