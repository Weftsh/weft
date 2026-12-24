use std::sync::atomic::{AtomicU64, Ordering};

use weft_adapter_fakes::{FakeServers, ManualClock, MemoryServers, SequentialIds, TestSealer, TestSshKeys};
use weft_domain::{Arch, ServerConnection, TeamId};
use weft_ports::{KeySeen, ServerStore};
use weft_testkit::block_on;

use super::*;
use crate::connect::Connect;
use crate::logs::SHORTEST_REDACTED;

pub(super) const UBUNTU: &str = "x86_64\n--- os-release\nPRETTY_NAME=\"Ubuntu 24.04.1 LTS\"\nVERSION_ID=\"24.04\"\nID=ubuntu\n\
--- weft\nsystemd=yes\nsystemd 255 (255.4-1ubuntu8.18)\n+PAM +AUDIT +SELINUX\nroot=root\nMemTotal:        2014340 kB\n";

pub(super) struct World {
    pub store: MemoryServers,
    pub sealer: TestSealer,
    pub servers: FakeServers,
    pub clock: ManualClock,
    pub connection: ServerConnection,
    /// The stamp of the last install.
    stamped: AtomicU64,
}

impl World {
    /// Installs through `shell`, written down in the world's own store.
    pub(super) fn over<'a, R>(
        &'a self,
        shell: &'a R,
    ) -> Install<'a, MemoryServers, MemoryServers, TestSealer, R, ManualClock> {
        Install { store: &self.store, installs: &self.store, sealer: &self.sealer, shell, clock: &self.clock }
    }

    /// The release for the next install, stamped later than the one before, as the control plane stamps it.
    pub(super) fn release(&self) -> Release<'static> {
        Release { stamp: self.stamped.fetch_add(1, Ordering::Relaxed) + 1, ..test_release() }
    }
}

/// A server connected as `deploy@203.0.113.10` whose key was added, answering the facts with `facts` and
/// the script with `script`.
pub(super) fn world(facts: &'static str, script: (u32, &'static str)) -> World {
    let (store, keys, sealer) = (MemoryServers::default(), TestSshKeys::default(), TestSealer::default());
    let (ids, clock) = (SequentialIds::default(), ManualClock::at(5));
    let connect = Connect { store: &store, keys: &keys, sealer: &sealer, ids: &ids, clock: &clock };
    let connection =
        block_on(connect.connect(&TeamId::first(), None, "203.0.113.10", Some("deploy"), None, true))
            .unwrap();
    let servers = FakeServers::default();
    servers.add("203.0.113.10", move |command, _stdin| {
        if command == FACTS_COMMAND {
            (0, facts.as_bytes().to_vec(), Vec::new())
        } else {
            (script.0, script.1.as_bytes().to_vec(), Vec::new())
        }
    });
    servers.authorize("203.0.113.10", "deploy", &connection.key.as_ref().unwrap().public_key);
    World { store, sealer, servers, clock, connection, stamped: AtomicU64::new(0) }
}

fn install(world: &World) -> Result<Installed, InstallError> {
    install_with(world, None)
}

fn install_with(world: &World, password: Option<&str>) -> Result<Installed, InstallError> {
    let install = world.over(&world.servers);
    block_on(install.install(world.connection.id.as_str(), &world.release(), password, false))
}

pub(super) fn commands(world: &World) -> Vec<String> {
    world.servers.ran().into_iter().map(|r| r.command).collect()
}

#[test]
fn reads_what_a_server_says_about_itself() {
    let facts = read_facts(UBUNTU);
    assert_eq!(facts.machine, "x86_64");
    assert!(facts.os_release.contains("ID=ubuntu") && !facts.os_release.contains("systemd"));
    assert_eq!((facts.systemd, facts.systemd_version), (true, Some(255)));
    assert_eq!((facts.root, facts.memory_kib), (RootAccess::Root, Some(2_014_340)));
    let bare = read_facts("armv7l\n--- os-release\n--- weft\nsystemd=no\nroot=no\n");
    assert_eq!(
        (bare.root, bare.systemd, bare.systemd_version, bare.memory_kib),
        (RootAccess::No, false, None, None)
    );
}

#[test]
fn checks_the_server_then_runs_the_script_as_root_with_an_install_key_and_pins_its_key() {
    let world = world(UBUNTU, (0, "Weft is installed"));
    let installed = install(&world).unwrap();
    assert_eq!((installed.check.arch, installed.check.system.as_str()), (Arch::X86_64, "Ubuntu 24.04.1 LTS"));
    assert_eq!(installed.log, "Weft is installed");
    assert_eq!(commands(&world), [FACTS_COMMAND, "bash -s 2>&1"]);
    let script = String::from_utf8(world.servers.ran()[1].stdin.clone()).unwrap();
    assert!(script.contains(&format!("WEFT_SERVER_ID={}\n", world.connection.id)));
    let key = script.lines().find_map(|line| line.strip_prefix("WEFT_AGENT_TOKEN=")).unwrap();
    let release = test_release();
    let keys = crate::ServerKeys { auth: release.keys };
    assert_eq!(keys.check(key), None, "never the server's own key, which lasts as long as the server");
    let named = keys.check_install(key).expect("an install key the control plane signed");
    assert_eq!(
        (named.server, named.team, named.stamp),
        (world.connection.id.clone(), weft_domain::TeamId::first(), release.stamp)
    );
    let pinned = block_on(world.store.connection(&TeamId::first(), &world.connection.id)).unwrap().unwrap();
    assert!(pinned.host_key.is_some_and(|key| key.starts_with("ssh-ed25519 ")));
    // The release is checked against the key the control plane was built with, written in (decision 0189).
    let checked =
        format!("fetch_release \"$release\" \"$archive\" \"$tmp\" \"{}\"\n", release.release_key.unwrap());
    assert!(script.contains(&checked), "the script checks Weft's signature with the control plane's key");
}

#[test]
fn a_server_weft_makes_checks_its_release_against_weft_s_key_too() {
    let release = test_release();
    let server = weft_domain::ServerId::parse("srv_cloud").unwrap();
    let script = release.cloud_script_for(&server).unwrap();
    let checked =
        format!("fetch_release \"$release\" \"$archive\" \"$tmp\" \"{}\"\n", release.release_key.unwrap());
    assert!(script.contains(&checked));
}

/// The script's log says it too, which nobody reads of an install that worked.
#[test]
fn warns_whoever_installs_a_server_when_the_control_plane_could_not_check_wefts_signature() {
    let world = world(UBUNTU, (0, "Weft is installed"));
    assert!(install(&world).unwrap().check.warnings.is_empty(), "nothing to warn of with the key");
    let install = world.over(&world.servers);
    let keyless = Release { release_key: None, ..world.release() };
    let installed = block_on(install.install(world.connection.id.as_str(), &keyless, None, false)).unwrap();
    assert_eq!(installed.check.warnings, [UNSIGNED]);
}

#[test]
fn becomes_root_with_sudo_when_the_user_is_not() {
    let world = world(
        "aarch64\n--- os-release\nPRETTY_NAME=\"Debian GNU/Linux 13 (trixie)\"\nVERSION_ID=\"13\"\nID=debian\n--- weft\n\
         systemd=yes\nroot=sudo\n",
        (0, "done"),
    );
    install(&world).unwrap();
    assert_eq!(commands(&world)[1], "sudo -n bash -s 2>&1");
}

#[test]
fn installs_nothing_on_a_server_that_cannot_run_weft() {
    let world = world(
        "x86_64\n--- os-release\nPRETTY_NAME=\"CentOS Linux 7\"\nVERSION_ID=\"7\"\nID=centos\n--- weft\n\
         systemd=yes\nroot=no\n",
        (0, "done"),
    );
    let Err(InstallError::Unfit(problems)) = install(&world) else { panic!("installed on CentOS") };
    assert_eq!(problems.len(), 2, "{problems:?}");
    assert_eq!(commands(&world), [FACTS_COMMAND]);
}

#[test]
fn refuses_a_server_whose_key_changed_since_it_was_first_seen() {
    let world = world(UBUNTU, (0, "done"));
    install(&world).unwrap();
    world.servers.rekey("203.0.113.10");
    let refused = install(&world);
    assert!(matches!(refused, Err(InstallError::Remote(RemoteError::HostKeyChanged { .. }))), "{refused:?}");
    assert_eq!(commands(&world).len(), 2, "nothing more ran");
}

#[test]
fn says_what_the_script_said_when_it_stops() {
    let world = world(UBUNTU, (22, "curl: (22) The requested URL returned error: 404"));
    let Err(InstallError::ScriptFailed { status, log }) = install(&world) else { panic!("it stopped") };
    assert_eq!(status, Some(22));
    assert!(log.contains("404"));
}

#[test]
fn says_how_far_the_script_got_when_it_runs_out_of_time() {
    let world = world(UBUNTU, (0, "Reading package lists...\nFetched 31.2 MB in 4min 2s"));
    world.servers.outlasting("203.0.113.10", "bash -s 2>&1");
    let refused = install(&world);
    let Err(InstallError::TimedOut { seconds, log }) = &refused else { panic!("{refused:?}") };
    assert_eq!((*seconds, log.as_str()), (600, "Reading package lists...\nFetched 31.2 MB in 4min 2s"));
    let said = refused.unwrap_err().to_string();
    assert!(said.contains("still running after 600 seconds") && said.ends_with("in 4min 2s"), "{said}");
}

#[test]
fn installs_nothing_on_a_server_another_team_connected() {
    let world = world(UBUNTU, (0, "done"));
    let install = world.over(&world.servers);
    let other = TeamId::parse("team_other").unwrap();
    let theirs = Release { team: &other, ..test_release() };
    let refused = block_on(install.install(world.connection.id.as_str(), &theirs, None, false));
    assert!(matches!(refused, Err(InstallError::Connect(ConnectError::NotFound(_)))), "{refused:?}");
    assert!(commands(&world).is_empty(), "nothing ran on the server");
}

#[test]
fn says_when_the_key_was_never_added() {
    let world = world(UBUNTU, (0, "done"));
    let fresh = FakeServers::default();
    fresh.add("203.0.113.10", |_, _| (0, Vec::new(), Vec::new()));
    let install = world.over(&fresh);
    let refused = block_on(install.install(world.connection.id.as_str(), &test_release(), None, false));
    assert!(matches!(refused, Err(InstallError::Remote(RemoteError::KeyRefused(_)))), "{refused:?}");
}

/// Revoked (decision 0070): Weft has no way in, says so, and sends nothing.
pub(super) fn revoke(world: &World) {
    let held = KeySeen::Key(&world.connection.key.as_ref().unwrap().public_key);
    let team = TeamId::first();
    assert!(block_on(world.store.swap_key(&team, &world.connection.id, held, None)).unwrap());
}

#[test]
fn a_server_whose_key_was_revoked_is_told_to_rotate_and_sent_nothing() {
    let world = world(UBUNTU, (0, "Weft is installed"));
    revoke(&world);
    let refused = install(&world);
    assert!(matches!(&refused, Err(InstallError::NoKey(id)) if *id == world.connection.id), "{refused:?}");
    assert!(refused.unwrap_err().to_string().contains("weft servers rotate-key srv_"));
    assert!(commands(&world).is_empty());
}

#[test]
fn a_one_time_password_adds_weft_s_key_and_the_install_goes_on_with_the_key() {
    let world = world(UBUNTU, (0, "Weft is installed"));
    let key = world.connection.key.as_ref().unwrap().public_key.clone();
    world.servers.unauthorize("203.0.113.10", "deploy", &key);
    world.servers.set_password("203.0.113.10", "deploy", "one-time-secret");
    install_with(&world, Some("one-time-secret")).unwrap();
    assert_eq!(world.servers.authorized("203.0.113.10", "deploy"), [key]);
    assert_eq!(commands(&world), [weft_ports::KEY_EDIT_COMMAND, FACTS_COMMAND, "bash -s 2>&1"]);
    let said: Vec<u8> =
        world.servers.ran().into_iter().flat_map(|r| [r.command.into_bytes(), r.stdin]).flatten().collect();
    assert!(
        !String::from_utf8_lossy(&said).contains("one-time-secret"),
        "the password is sent to no command"
    );
    let kept = block_on(world.store.connection(&TeamId::first(), &world.connection.id)).unwrap().unwrap();
    assert!(kept.host_key.is_some(), "the server's own key is kept from the first contact");
}

#[test]
fn a_password_the_server_refuses_installs_nothing_and_is_not_repeated() {
    let world = world(UBUNTU, (0, "Weft is installed"));
    world.servers.set_password("203.0.113.10", "deploy", "one-time-secret");
    let refused = install_with(&world, Some("guessed-wrong"));
    assert!(matches!(refused, Err(InstallError::Remote(RemoteError::PasswordRefused(_)))), "{refused:?}");
    let said = refused.unwrap_err().to_string();
    assert!(said.contains("refused the password") && !said.contains("guessed-wrong"), "{said}");
    assert!(commands(&world).is_empty());
}

#[test]
fn shows_the_last_lines_of_an_install_cut_short_and_no_more_than_64_kb_of_them() {
    let lines: Vec<String> = (1..=1_000).map(|n| format!("line {n}")).collect();
    let shown = end_of_log(format!("{}\n", lines.join("\n")).as_bytes(), "wse1.a-key");
    assert_eq!(shown.lines().collect::<Vec<_>>(), lines[800..]);
    // One line without an end, of characters of three bytes each.
    let shown = end_of_log("€".repeat(100_000).as_bytes(), "wse1.a-key");
    assert!(shown.len() <= 64 * 1024 && shown.len() > 64 * 1024 - 3, "{} bytes", shown.len());
    assert!(shown.chars().all(|c| c == '€'));
}

#[test]
fn an_install_cut_short_inside_its_key_shows_none_of_it() {
    let key = "wse1.team_a.srv_1.5.0123456789abcdef";
    for kept in [key.len(), key.len() - 1, SHORTEST_REDACTED] {
        let said = format!("WEFT_AGENT_TOKEN={key}\nWEFT_AGENT_TOKEN={}", &key[..kept]);
        let shown = end_of_log(said.as_bytes(), key);
        assert_eq!(shown, "WEFT_AGENT_TOKEN=[redacted]\nWEFT_AGENT_TOKEN=[redacted]", "{kept} bytes kept");
    }
}

/// The server's errors come after its output, so a key cut at the end of the output is in the middle of what was said.
#[test]
fn a_key_cut_in_the_output_is_hidden_when_errors_follow_it() {
    let key = "wse1.team_a.srv_1.5.0123456789abcdef";
    let errors = "-bash: warning: setlocale: LC_ALL: cannot change locale";
    for kept in SHORTEST_REDACTED..=key.len() {
        let said = format!("+ WEFT_AGENT_TOKEN={}{errors}", &key[..kept]);
        assert_eq!(
            end_of_log(said.as_bytes(), key),
            format!("+ WEFT_AGENT_TOKEN=[redacted]{errors}"),
            "{kept} bytes kept"
        );
    }
}
