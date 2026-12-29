use std::path::Path;
use std::process::Command;

use weft_domain::ServerId;
use weft_testkit::TempDir;

use crate::server_install::test_release;

/// The agent's settings after an install in `etc`, which is told `told` of where the internet reaches the server.
fn installed(etc: &Path, told: Option<&str>) -> String {
    let script = test_release().script_for(&ServerId::parse("srv_abc").unwrap()).unwrap();
    let from = script.find("# agent settings: begin").unwrap();
    let to = script.find("# agent settings: end").unwrap();
    let section = script[from..to].replace("/etc/weft", etc.to_str().unwrap());
    // The weft group is a server's.
    let section = format!("chown() {{ :; }}\nhttp_port=80\n{section}");
    let mut bash = Command::new("bash");
    bash.env("LC_ALL", "C").args(["-euo", "pipefail", "-c", &section]).env_remove("WEFT_PUBLIC_ADDRESS");
    if let Some(told) = told {
        bash.env("WEFT_PUBLIC_ADDRESS", told);
    }
    let ran = bash.output().unwrap();
    assert!(ran.status.success(), "{}", String::from_utf8_lossy(&ran.stderr));
    std::fs::read_to_string(etc.join("agent.env")).unwrap()
}

/// The lines that say where the internet reaches the server.
fn reached_at(settings: &str) -> Vec<&str> {
    settings.lines().filter(|line| line.starts_with("WEFT_PUBLIC_ADDRESS")).collect()
}

/// Behind NAT its agent would say a private address, which no name is pointed at (decision 0050), so an upgrade that
/// forgot the one its operator wrote took the server's apps out of DNS.
#[test]
fn an_install_keeps_where_its_operator_said_the_server_is_reached() {
    let etc = TempDir::new("install-agent-env");
    let first = installed(etc.path(), None);
    assert_eq!(reached_at(&first), [""; 0], "left to the agent, which follows the server's own address");
    std::fs::write(etc.path().join("agent.env"), format!("{first}WEFT_PUBLIC_ADDRESS=95.217.0.50\n"))
        .unwrap();
    let kept = installed(etc.path(), None);
    assert_eq!(
        reached_at(&kept),
        ["WEFT_PUBLIC_ADDRESS=95.217.0.50"],
        "as the guide tells its operator to set it"
    );
    assert_eq!(installed(etc.path(), None), kept, "however often it is installed");
    assert_eq!(reached_at(&installed(etc.path(), Some("95.217.0.51"))), ["WEFT_PUBLIC_ADDRESS=95.217.0.51"]);
}

/// The guide has a server behind a proxy name that proxy's authority there: forgotten by the next install, which a
/// halted rollout asks for, the server would refuse every release again.
#[test]
fn an_install_keeps_the_root_certificates_its_operator_named() {
    let etc = TempDir::new("install-agent-env-roots");
    let first = installed(etc.path(), None);
    let named = format!("{first}SSL_CERT_FILE=/etc/old.crt\nSSL_CERT_FILE=/etc/proxy.crt\n");
    std::fs::write(etc.path().join("agent.env"), named).unwrap();
    let kept = installed(etc.path(), None);
    assert_eq!(kept, format!("{first}SSL_CERT_FILE=/etc/proxy.crt\n"), "the one in effect, once");
    assert_eq!(installed(etc.path(), None), kept, "however often it is installed");
}

/// Every other setting is this install's: an agent token left from the last one would keep the agent from calling in.
#[test]
fn an_install_writes_every_other_setting_afresh() {
    let etc = TempDir::new("install-agent-env-afresh");
    let first = installed(etc.path(), None);
    let old = "WEFT_AGENT_TOKEN=an-older-one\nWEFT_DISK_FLOOR=1\nWEFT_PUBLIC_ADDRESS=\nSSL_CERT_FILE=\n";
    std::fs::write(etc.path().join("agent.env"), old).unwrap();
    assert_eq!(installed(etc.path(), None), first);
}
