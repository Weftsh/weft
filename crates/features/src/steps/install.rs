//! `install.feature`: `weft servers install` against the real control plane, with the server in memory.

use std::sync::LazyLock;

use cucumber::{given, then, when};
use weft_adapter_crypto::{Ed25519Signer, sha256_hex};
use weft_domain::call_key::{Call, CallSignature, KEY_HEADER, SIGNATURE_HEADER};
use weft_ports::{Clock, Signer};

use crate::world::Weft;

/// The key pair the server's agent made when it was installed, which signs every call it makes (decision 0181).
static AGENT: LazyLock<Ed25519Signer> = LazyLock::new(Ed25519Signer::ephemeral);
/// A key pair of someone else's, who holds a copy of what the server keeps.
static OTHER: LazyLock<Ed25519Signer> = LazyLock::new(Ed25519Signer::ephemeral);

pub(crate) const UBUNTU: &str = "PRETTY_NAME=\"Ubuntu 24.04.1 LTS\"\nVERSION_ID=\"24.04\"\nID=ubuntu\n";
const CENTOS: &str = "PRETTY_NAME=\"CentOS Linux 7 (Core)\"\nVERSION_ID=\"7\"\nID=centos\n";
const JAMMY: &str = "PRETTY_NAME=\"Ubuntu 22.04.5 LTS\"\nVERSION_ID=\"22.04\"\nID=ubuntu\n";
const BOOKWORM: &str = "PRETTY_NAME=\"Debian GNU/Linux 12 (bookworm)\"\nVERSION_ID=\"12\"\nID=debian\n";

/// The public key the scenario's last `weft servers connect` printed.
pub(crate) fn printed_key(world: &Weft) -> String {
    world
        .history
        .iter()
        .rev()
        .filter(|(command, _)| command.contains("servers connect"))
        .find_map(|(_, outcome)| {
            let start = outcome.stdout.find("ssh-ed25519 ")?;
            let line = outcome.stdout.get(start..)?.split_whitespace().take(3).collect::<Vec<_>>().join(" ");
            // The end of the `echo '...'` that adds it.
            Some(line.trim_end_matches(['\'', '"']).to_owned())
        })
        .expect("no `weft servers connect` printed a key")
}

/// A server at `host` with `os_release`, answering the facts as a fresh one would and the script with
/// what the real one prints last.
pub(crate) fn add_server(world: &mut Weft, host: &str, os_release: &'static str, root: &'static str) {
    add_server_with(world, host, os_release, root, systemd_of(os_release));
}

/// The systemd each system comes with: 255 on Ubuntu 24.04, 249 on 22.04, 252 on Debian 12, 219 on CentOS 7.
fn systemd_of(os_release: &str) -> u32 {
    match os_release {
        JAMMY => 249,
        BOOKWORM => 252,
        CENTOS => 219,
        _ => 255,
    }
}

/// A server as `add_server` makes it, saying its systemd is `systemd`.
fn add_server_with(world: &mut Weft, host: &str, os_release: &'static str, root: &'static str, systemd: u32) {
    add_answering(world, host, os_release, root, systemd, "Weft is installed\n");
}

/// A server answering the facts as a fresh one would, and the script with `said`.
fn add_answering(
    world: &mut Weft,
    host: &str,
    os_release: &'static str,
    root: &'static str,
    systemd: u32,
    said: &str,
) {
    let said = said.as_bytes().to_vec();
    let servers = world.ssh.as_ref().expect("the control plane is not running");
    servers.add(host, move |command, _stdin| {
        if command == weft_application::FACTS_COMMAND {
            let facts = format!(
                "x86_64\n--- os-release\n{os_release}--- weft\nsystemd=yes\nsystemd {systemd} ({systemd}.4-1)\n\
                 root={root}\nMemTotal:        4014340 kB\n"
            );
            (0, facts.into_bytes(), Vec::new())
        } else {
            (0, said.clone(), Vec::new())
        }
    });
}

fn system(name: &str) -> &'static str {
    match name {
        "Ubuntu 24.04" => UBUNTU,
        "CentOS 7" => CENTOS,
        "Ubuntu 22.04" => JAMMY,
        "Debian 12" => BOOKWORM,
        other => panic!("no system called {other} in these scenarios"),
    }
}

#[given(regex = r"^the server at (\S+) runs (Ubuntu 24\.04|CentOS 7)$")]
fn server_runs(world: &mut Weft, host: String, name: String) {
    add_server(world, &host, system(&name), "root");
}

#[given(
    regex = r"^the server at (\S+) runs (Ubuntu 24\.04|Ubuntu 22\.04|Debian 12|CentOS 7) and has Weft's key$"
)]
fn server_runs_with_key(world: &mut Weft, host: String, name: String) {
    let root = if name == "CentOS 7" { "no" } else { "root" };
    add_server(world, &host, system(&name), root);
    let key = printed_key(world);
    world.ssh.as_ref().unwrap().authorize(&host, "deploy", &key);
}

#[given(regex = r"^the server at (\S+) runs Ubuntu 24\.04 with systemd (\d+) and has Weft's key$")]
fn server_with_systemd(world: &mut Weft, host: String, systemd: u32) {
    add_server_with(world, &host, UBUNTU, "root", systemd);
    let key = printed_key(world);
    world.ssh.as_ref().unwrap().authorize(&host, "deploy", &key);
}

#[given(regex = r"^the server at (\S+) runs Ubuntu 24\.04 and has Weft's key, and (\S+) may use sudo$")]
fn server_with_sudo(world: &mut Weft, host: String, user: String) {
    add_server(world, &host, UBUNTU, "sudo");
    let key = printed_key(world);
    world.ssh.as_ref().unwrap().authorize(&host, &user, &key);
}

#[given(
    regex = r"^the server at (\S+) runs Ubuntu 24\.04 and has Weft's key, and its install outlasts Weft's wait$"
)]
fn server_outlasting(world: &mut Weft, host: String) {
    let said = "the archive's indexes did not all download, so they are fetched again in 10 s\n";
    add_answering(world, &host, UBUNTU, "root", 255, said);
    world.ssh.as_ref().unwrap().outlasting(&host, "bash -s 2>&1");
    let key = printed_key(world);
    world.ssh.as_ref().unwrap().authorize(&host, "deploy", &key);
}

#[given(
    regex = r"^the server at (\S+) runs Ubuntu 24\.04 and has Weft's key, and its install says more than Weft listens to$"
)]
fn server_flooding(world: &mut Weft, host: String) {
    let line = "dpkg: error: this line comes back for ever\n";
    let said = line.repeat(weft_ports::MOST_SAID / line.len() + 1);
    add_answering(world, &host, UBUNTU, "root", 255, &said);
    let key = printed_key(world);
    world.ssh.as_ref().unwrap().authorize(&host, "deploy", &key);
}

#[given(regex = r"^the server at (\S+) presents another host key$")]
#[when(regex = r"^the server at (\S+) presents another host key$")]
fn server_rekeyed(world: &mut Weft, host: String) {
    world.ssh.as_ref().unwrap().rekey(&host).expect("no such server");
}

/// The install scripts `host` was sent, with the command each ran under: not the questions before them, a change to
/// `authorized_keys`, nor a sign-in to check a key.
fn scripts(world: &Weft, host: &str) -> Vec<(String, String)> {
    world
        .ssh
        .as_ref()
        .unwrap()
        .ran()
        .into_iter()
        .filter(|ran| ran.host == host && ran.command.contains("bash -s"))
        .map(|ran| (ran.command, String::from_utf8_lossy(&ran.stdin).into_owned()))
        .collect()
}

#[then(regex = r"^the server at (\S+) ran the install script as root, (once|twice)$")]
fn ran_as_root(world: &mut Weft, host: String, times: String) {
    let scripts = scripts(world, &host);
    assert_eq!(scripts.len(), if times == "once" { 1 } else { 2 }, "{scripts:?}");
    for (command, script) in &scripts {
        assert_eq!(command, "bash -s 2>&1");
        assert!(
            script.contains("WEFT_SERVER_ID=srv_1\n")
                && script.contains("systemctl restart weft-firewall weft-runtime weft-agent")
        );
    }
}

#[then("the install left the server's SSH and firewall as its owner keeps them")]
fn left_as_kept(world: &mut Weft) {
    for (_, script) in scripts(world, "203.0.113.10") {
        // The uninstall it leaves there runs later, and says where root's own choice about passwords stays (decision 2034).
        let (before, rest) = script.split_once("<<'WEFT_UNINSTALL'\n").expect("no uninstall in the script");
        let (uninstall, after) = rest.split_once("\nWEFT_UNINSTALL\n").expect("the uninstall has no end");
        for run in [before, after] {
            assert!(!run.contains("<<WEFT_LOCKDOWN") && !run.contains("sshd_config.d"));
        }
        let named = uninstall.lines().filter(|line| line.contains("sshd_config.d"));
        let only_said = |line: &str| ["if [ -e ", "  echo "].iter().any(|start| line.starts_with(start));
        assert!(named.into_iter().all(only_said), "{uninstall}");
    }
}

#[then(regex = r"^the server at (\S+) ran the install script with sudo$")]
fn ran_with_sudo(world: &mut Weft, host: String) {
    let commands: Vec<String> = scripts(world, &host).into_iter().map(|(command, _)| command).collect();
    assert_eq!(commands, ["sudo -n bash -s 2>&1"]);
}

#[then(regex = r"^the server at (\S+) never ran the install script$")]
fn never_ran(world: &mut Weft, host: String) {
    assert!(scripts(world, &host).is_empty());
}

/// The agent key the last install script gave srv_1.
fn installed_key(world: &Weft) -> String {
    installed_keys(world).pop().expect("no install script ran")
}

/// The agent key each install script gave srv_1, the first first.
fn installed_keys(world: &Weft) -> Vec<String> {
    let scripts = world.ssh.as_ref().unwrap().ran();
    let sent = scripts.iter().map(|ran| String::from_utf8_lossy(&ran.stdin).into_owned());
    let lines = sent.filter_map(|script| {
        script.lines().find_map(|line| line.strip_prefix("WEFT_AGENT_TOKEN=")).map(str::to_owned)
    });
    lines.collect()
}

#[then("the install script gave the agent a key of its own, not the operator's agent token")]
fn a_key_of_its_own(world: &mut Weft) {
    let key = installed_key(world);
    assert_ne!(key, crate::world::AGENT_TOKEN);
    assert!(key.contains("srv_1"), "{key}");
}

/// What the control plane answered an agent: its status, the key it handed over, and what it said.
struct Answer {
    status: u16,
    handed: Option<String>,
    said: String,
}

/// What the control plane answers an agent holding `key` that asks for work as `server`, its call signed by `pair`.
async fn asked(world: &Weft, key: String, server: &str, pair: Option<&Ed25519Signer>) -> Answer {
    let url = format!("{}/v1/agent/claim", world.api.clone().expect("the control plane is not running"));
    let body = serde_json::to_vec(&serde_json::json!({ "server": server, "version": "0.1.0" })).unwrap();
    let authorization = format!("Bearer {key}");
    let at_ms = world.clock.as_ref().expect("the control plane has no clock").now().as_millis();
    let signed = pair.map(|pair| signed(pair, &body, &authorization, at_ms));
    tokio::task::spawn_blocking(move || {
        let agent: ureq::Agent = ureq::Agent::config_builder().http_status_as_error(false).build().into();
        let request = agent.post(&url).header("Authorization", &authorization);
        let request =
            signed.into_iter().flatten().fold(request, |request, (name, value)| request.header(name, value));
        let response = request.header("Content-Type", "application/json").send(&body).unwrap();
        let handed = response.headers().get(weft_contracts::SERVER_KEY_HEADER);
        let handed = handed.and_then(|value| value.to_str().ok()).map(str::to_owned);
        let status = response.status().as_u16();
        Answer { status, handed, said: response.into_body().read_to_string().unwrap_or_default() }
    })
    .await
    .unwrap()
}

/// The headers that sign a claim carrying `body` and `authorization` with `pair` at `at_ms`, as the agent signs it.
fn signed(pair: &Ed25519Signer, body: &[u8], authorization: &str, at_ms: u64) -> [(&'static str, String); 2] {
    let body_sha256 = sha256_hex(body);
    let call =
        Call { method: "POST", path: "/v1/agent/claim", at_ms, body_sha256: &body_sha256, authorization };
    let signature = CallSignature { at_ms, signature: pair.sign(&call.message()) };
    [(KEY_HEADER, pair.public_key()), (SIGNATURE_HEADER, signature.write())]
}

async fn ask_with(world: &Weft, key: String, server: &str) -> u16 {
    asked(world, key, server, Some(&AGENT)).await.status
}

#[then(
    regex = r"^an agent holding that key is handed the server's own key each time it asks for work as (\S+)$"
)]
async fn handed_its_own_key(world: &mut Weft, server: String) {
    let install = installed_key(world);
    for _ in 0..2 {
        let answer = asked(world, install.clone(), &server, Some(&AGENT)).await;
        assert_eq!(answer.status, 200, "{}", answer.said);
        let (own, _) = weft_domain::ServerKey::read(&answer.handed.expect("no key was handed over"))
            .expect("the server's own key, not another install key");
        assert_eq!(own.server.as_str(), server);
    }
}

#[given(regex = r"^the agent asked for work as (\S+) with the key it was handed$")]
#[when(regex = r"^the agent asks for work as (\S+) with the key it was handed$")]
async fn asks_with_its_own_key(world: &mut Weft, server: String) {
    let install = installed_key(world);
    calls_in_with(world, install, &server).await;
}

/// The agent of an install whose key is `install` calls in as `server`, and again with the key it is handed.
pub(crate) async fn calls_in_with(world: &mut Weft, install: String, server: &str) {
    let handed = asked(world, install, server, Some(&AGENT)).await.handed.expect("no key was handed over");
    let answer = asked(world, handed.clone(), server, Some(&AGENT)).await;
    assert_eq!((answer.status, answer.handed), (200, None), "{}", answer.said);
    world.handed_key = Some(handed);
}

#[then("an agent holding the first install's key is refused, and told to install the server again")]
async fn spent(world: &mut Weft) {
    let first = installed_keys(world).into_iter().next().expect("no install script ran");
    let answer = asked(world, first, "srv_1", Some(&AGENT)).await;
    assert_eq!((answer.status, answer.handed), (401, None), "{}", answer.said);
    assert!(answer.said.contains("install it again"), "{}", answer.said);
}

#[then(regex = r"^an agent holding that key may ask for work as (\S+)$")]
async fn may_ask_as(world: &mut Weft, server: String) {
    assert_eq!(ask_with(world, installed_key(world), &server).await, 200);
}

#[then(regex = r"^an agent holding that key is refused when it asks for work as (\S+)$")]
async fn refused_as(world: &mut Weft, server: String) {
    assert_eq!(ask_with(world, installed_key(world), &server).await, 403);
}

#[then("an agent holding that key with one character changed is refused")]
async fn changed_key_refused(world: &mut Weft) {
    let key = installed_key(world);
    let last = key.chars().last().expect("an empty key");
    let changed = format!("{}{}", &key[..key.len() - 1], if last == '0' { '1' } else { '0' });
    assert_eq!(ask_with(world, changed, "srv_1").await, 401);
}

#[then(
    "someone holding a copy of the server's own key is refused, whether they sign nothing or sign with a key pair of \
     their own"
)]
async fn own_key_copy_refused(world: &mut Weft) {
    let own = world.handed_key.clone().expect("no agent was handed the server's own key");
    for (pair, how) in [(None, "unsigned"), (Some(&*OTHER), "signed with another key pair")] {
        let answer = asked(world, own.clone(), "srv_1", pair).await;
        assert_eq!((answer.status, answer.handed), (401, None), "{}", answer.said);
        assert!(answer.said.contains(&format!("srv_1's key {how}")), "{}", answer.said);
    }
}

#[then(regex = r"^the server's agent may still ask for work as (\S+)$")]
#[when(regex = r"^the server's agent asks for work as (\S+) again$")]
async fn agent_still_asks(world: &mut Weft, server: String) {
    let own = world.handed_key.clone().expect("no agent was handed the server's own key");
    let answer = asked(world, own, &server, Some(&AGENT)).await;
    assert_eq!((answer.status, answer.handed), (200, None), "{}", answer.said);
}

#[then(
    "an agent holding that key that signs nothing is refused, and told to install the server with this release"
)]
async fn unsigned_install_refused(world: &mut Weft) {
    let answer = asked(world, installed_key(world), "srv_1", None).await;
    assert_eq!((answer.status, answer.handed), (401, None), "{}", answer.said);
    assert!(answer.said.contains("with this control plane's release"), "{}", answer.said);
}

#[then("someone else holding that key is refused, and told someone may hold a copy of the install")]
async fn install_copy_refused(world: &mut Weft) {
    let answer = asked(world, installed_key(world), "srv_1", Some(&OTHER)).await;
    assert_eq!((answer.status, answer.handed), (401, None), "{}", answer.said);
    assert!(answer.said.contains("someone else may hold a copy of the install"), "{}", answer.said);
}
