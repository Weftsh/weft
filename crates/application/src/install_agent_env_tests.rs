use std::path::Path;
use std::process::Command;

use weft_domain::ServerId;
use weft_testkit::TempDir;

use crate::server_install::test_release;

/// What an install in `etc`, told `told` of where the internet reaches the server, leaves in the file `<part>.env`, and
/// all it says.
fn ran(part: &str, etc: &Path, told: Option<&str>) -> (String, String) {
    let script = test_release().script_for(&ServerId::parse("srv_abc").unwrap()).unwrap();
    let section = |name: &str| {
        let from = script.find(&format!("# {name}: begin")).unwrap();
        let to = script.find(&format!("# {name}: end")).unwrap();
        script[from..to].replace("/etc/weft", etc.to_str().unwrap())
    };
    let (left_out, written) = (section("settings left out"), section(&format!("{part} settings")));
    // The weft group is a server's.
    let section = format!("chown() {{ :; }}\nhttp_port=80\nhttps_port=8443\n{left_out}{written}");
    let mut bash = Command::new("bash");
    bash.env("LC_ALL", "C").args(["-euo", "pipefail", "-c", &section]).env_remove("WEFT_PUBLIC_ADDRESS");
    if let Some(told) = told {
        bash.env("WEFT_PUBLIC_ADDRESS", told);
    }
    let ran = bash.output().unwrap();
    let said = [ran.stdout, ran.stderr].map(|said| String::from_utf8(said).unwrap());
    assert!(ran.status.success(), "{said:?}");
    assert_eq!(said[0], "", "what it says is for its operator, on standard error");
    (std::fs::read_to_string(etc.join(format!("{part}.env"))).unwrap(), said[1].clone())
}

/// The agent's settings after an install in `etc`, which is told `told` of where the internet reaches the server.
fn installed(etc: &Path, told: Option<&str>) -> String {
    ran("agent", etc, told).0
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

/// What an install says once it has left `names` out of the file `<part>.env` in `etc`.
fn left_out(part: &str, etc: &Path, names: &str) -> String {
    format!(
        "left out of {}/{part}.env, which every install writes afresh: {names}. Add again what you still want, then: \
         systemctl restart weft-{part}\n",
        etc.display()
    )
}

/// `self-host.sh` run again dropped `WEFT_GIT_BASE` without a word, and the next deploy failed for a reason of its own.
/// By name alone: a value may be a secret.
#[test]
fn an_install_names_the_settings_it_left_out_of_the_agents() {
    let etc = TempDir::new("install-agent-env-left-out");
    let first = ran("agent", etc.path(), None);
    assert_eq!(first.1, "", "a first install leaves nothing out");
    let old = "WEFT_SERVER_ID=srv_old\nWEFT_AGENT_TOKEN=an-older-one\nWEFT_PUBLIC_ADDRESS=95.217.0.50\n\
               WEFT_GIT_BASE=https://me:hunter2@git.example.com\nWEFT_DISK_FLOOR=5\nWEFT_DISK_FLOOR=7\n\
               WEFT_CPUS=\n# WEFT_MEMORY=1\n";
    std::fs::write(etc.path().join("agent.env"), old).unwrap();
    let (settings, said) = ran("agent", etc.path(), None);
    assert_eq!(settings, format!("{}WEFT_PUBLIC_ADDRESS=95.217.0.50\n", first.0));
    assert_eq!(said, left_out("agent", etc.path(), "WEFT_GIT_BASE WEFT_DISK_FLOOR"));
    assert!(!said.contains("hunter2") && !said.contains("an-older-one"), "{said}");
    assert_eq!(ran("agent", etc.path(), None), (settings, String::new()), "nothing was added since");
}

/// The guide has a router behind a proxy say so there.
#[test]
fn an_install_names_the_settings_it_left_out_of_the_routers() {
    let etc = TempDir::new("install-router-env-left-out");
    let first = ran("router", etc.path(), None);
    let written =
        "WEFT_DATA_DIR=/var/lib/weft\nWEFT_ROUTER_LISTEN=0.0.0.0:80\nWEFT_ROUTER_TLS_LISTEN=0.0.0.0:8443\n";
    assert_eq!(first, (written.to_owned(), String::new()));
    let added = "WEFT_TRUSTED_PROXIES=10.0.0.0/8\nWEFT_ROUTER_SCHEME=http\nWEFT_ROUTER_SCHEME=https\nWEFT_CPUS=\n#A=1\n";
    std::fs::write(etc.path().join("router.env"), format!("{written}{added}")).unwrap();
    let (settings, said) = ran("router", etc.path(), None);
    assert_eq!(settings, written);
    assert_eq!(said, left_out("router", etc.path(), "WEFT_TRUSTED_PROXIES WEFT_ROUTER_SCHEME"));
    assert_eq!(ran("router", etc.path(), None), first, "nothing was added since");
}

/// systemd reads a value over several lines, and one in any encoding: no part of it is taken for a name.
#[test]
fn an_install_says_no_part_of_a_value() {
    let etc = TempDir::new("install-agent-env-values");
    let old = b"PEM=\"-----BEGIN\nc2VjcmV0==\nsecret1=\\\"\nsecret2=x\n\"\nONE='a\nsecret3=x\n'\nRUNS_ON=a\\\nsecret4=x\n\
                BYTES=a\xffsecret5\n SPACED = secret6\nNONE=\"\"\nNOR=''\nOPEN=\"secret7\nsecret8=x\n";
    std::fs::write(etc.path().join("agent.env"), old).unwrap();
    let said = ran("agent", etc.path(), None).1;
    assert_eq!(said, left_out("agent", etc.path(), "PEM ONE RUNS_ON BYTES SPACED OPEN"));
}

/// A file of settings that the script comes to write is one its operator may add to.
#[test]
fn an_install_says_what_it_left_out_of_every_file_of_settings_it_writes() {
    let script = test_release().script_for(&ServerId::parse("srv_abc").unwrap()).unwrap();
    let files: Vec<&str> = script
        .lines()
        .filter_map(|line| line.strip_prefix("cat > ")?.split(' ').next())
        .filter(|file| file.ends_with(".env"))
        .collect();
    assert_eq!(files, ["/etc/weft/agent.env", "/etc/weft/router.env"]);
    for file in files {
        assert!(script.contains(&format!("\nsay_left_out {file} ")), "{file}");
    }
}
