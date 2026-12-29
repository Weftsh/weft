//! What `weft-ssh-keys-only` takes for a way in (decision 2034) is one to a real sshd: the lines that the tests of
//! `lets_in` count and do not count are put before an sshd of the test's own, and a key signs in to it by each.

use std::net::TcpListener;
use std::process::{Command, Stdio};

use weft_domain::ssh::keys_only::{Account, lets_in};
use weft_testkit::TempDir;

use crate::lockdown_tests::run;

/// An sshd of the test's own at 127.0.0.1, which lets root in by the `authorized_keys` of its folder. The test keeps the
/// listener and starts an sshd for each connection.
struct OwnSshd {
    dir: TempDir,
    listener: TcpListener,
}

impl OwnSshd {
    fn new() -> OwnSshd {
        let own = OwnSshd {
            dir: TempDir::new("authorized-keys"),
            listener: TcpListener::bind("127.0.0.1:0").unwrap(),
        };
        for key in ["host-key", "mine"] {
            run(&["ssh-keygen", "-q", "-t", "ed25519", "-N", "", "-C", "me", "-f", &own.at(key)]);
        }
        let settings = format!(
            "HostKey {}\nAuthorizedKeysFile {}\nStrictModes no\nUsePAM yes\nPidFile none\n\
             PermitRootLogin prohibit-password\nPasswordAuthentication no\n",
            own.at("host-key"),
            own.at("authorized_keys")
        );
        std::fs::write(own.at("sshd_config"), settings).unwrap();
        std::fs::create_dir_all("/run/sshd").unwrap();
        own
    }

    fn at(&self, name: &str) -> String {
        self.dir.path().join(name).to_string_lossy().into_owned()
    }

    fn said(&self, file: &str) -> String {
        std::fs::read_to_string(self.at(file)).unwrap_or_default()
    }

    /// Whether the key `mine` gets to a shell while `authorized_keys` holds this.
    fn lets_in(&self, keys: &str) -> bool {
        std::fs::write(self.at("authorized_keys"), keys).unwrap();
        self.signs_in("root") == "a shell\n"
    }

    /// What a shell there says to `user`, who comes with the key `mine`.
    fn signs_in(&self, user: &str) -> String {
        let port = self.listener.local_addr().unwrap().port().to_string();
        let client = Command::new("ssh")
            .args(["-F", "none", "-p", &port, "-i", &self.at("mine")])
            .args(["-o", "BatchMode=yes", "-o", "IdentitiesOnly=yes", "-o", "IdentityAgent=none"])
            .args(["-o", "StrictHostKeyChecking=no", "-o", "UserKnownHostsFile=/dev/null"])
            .args([&format!("{user}@127.0.0.1"), "echo a shell"])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let (connection, _) = self.listener.accept().unwrap();
        // It starts itself again for each connection, which takes its whole path.
        let sshd =
            ["/usr/sbin/sshd", "/usr/local/sbin/sshd"].into_iter().find(|at| std::fs::exists(at).unwrap());
        let mut serves = Command::new(sshd.expect("no sshd"))
            .args(["-i", "-f", &self.at("sshd_config"), "-E", &self.at("log")])
            .stdin(std::os::fd::OwnedFd::from(connection.try_clone().unwrap()))
            .stdout(std::os::fd::OwnedFd::from(connection))
            .spawn()
            .unwrap();
        let said = client.wait_with_output().unwrap();
        serves.wait().unwrap();
        String::from_utf8_lossy(&said.stdout).into_owned()
    }
}

#[test]
fn a_line_of_authorized_keys_counts_only_where_a_real_sshd_lets_its_key_in() {
    let sshd = OwnSshd::new();
    let mine = sshd.said("mine.pub");
    let blob = mine.split(' ').nth(1).unwrap();
    let print = |kind: &str, key: &str| (kind == "ssh-ed25519" && key == blob).then(|| "mine".to_owned());
    let line = |before: &str| format!("{before}ssh-ed25519 {blob} me\n");
    for before in [
        "",
        " \t",
        "\n# mine\n",
        "Restrict,PTY,X11-Forwarding,no-touch-required  ",
        "from=\"127.0.0.*,10.0.0.0/8\",no-pty\t",
        "environment=\"SAID=a \\\"command=\\\" b\" ",
        "agent-forwarding,no-port-forwarding,no-user-rc,no-verify-required ",
    ] {
        assert!(lets_in(&line(before), "mine", &print), "{before:?}");
        assert!(sshd.lets_in(&line(before)), "{before:?}: {}", sshd.said("log"));
    }
    for before in [
        "#",
        "# ",
        "  # ",
        "#\t",
        "#disabled: ",
        "REVOKED ",
        "// ",
        "no-restrict ",
        "no-ptyy ",
        "from ",
        "from=127.0.0.1 ",
        "from=\"127.0.0.1 ",
        "from=\"127.0.0.1\"x ",
        "from=\"127.0.0.1\",from=\"127.0.0.1\" ",
        "environment=\"no name\" ",
        "environment=\"=a\" ",
        "no-pty=\"yes\" ",
        "no-pty, no-user-rc ",
        "no-pty bogus ",
        "\u{a0}",
        "\u{b}",
        "command=\"echo no\" ",
        "expiry-time=\"20200101\" ",
        "cert-authority ",
    ] {
        assert!(!lets_in(&line(before), "mine", &print), "{before:?}");
        assert!(!sshd.lets_in(&line(before)), "sshd lets in what does not count: {before:?}");
    }
    let of_another_kind = format!("ssh-rsa {blob} me\n");
    assert!(!lets_in(&of_another_kind, "mine", &print) && !sshd.lets_in(&of_another_kind));
}

/// Root reads each of these files, and sshd, which opens it as the user, does not: `nobody`, whom every server has. Their
/// shell takes no commands, so sshd's log says whether the key was good.
#[test]
fn root_reads_a_file_as_the_account_only_where_a_real_sshd_finds_its_key_there() {
    let sshd = OwnSshd::new();
    let passwd = Command::new("getent").args(["passwd", "nobody"]).output().unwrap().stdout;
    let passwd = String::from_utf8(passwd).unwrap();
    let ids: Vec<u32> = passwd.split(':').skip(2).take(2).map(|id| id.parse().unwrap()).collect();
    let nobody = Account { name: "nobody".into(), id: ids[0], group: ids[1], home: "/".into() };
    let (folder, file) = (sshd.at("keys"), sshd.at("keys/authorized_keys"));
    run(&["mkdir", &folder]);
    std::fs::write(&file, sshd.said("mine.pub")).unwrap();
    let settings = sshd.said("sshd_config").replace(&sshd.at("authorized_keys"), &file);
    std::fs::write(sshd.at("sshd_config"), settings).unwrap();
    run(&["chmod", "755", &sshd.at("")]);
    let own = ids.iter().map(u32::to_string).collect::<Vec<_>>().join(":");
    let mut signed_in = 0;
    for (folders, folder_mode, files, mode, found) in [
        (own.as_str(), "700", own.as_str(), "600", true),
        ("0:0", "755", "0:0", "644", true),
        ("0:0", "755", &format!("0:{}", ids[1]), "640", true),
        (&own, "700", "0:0", "600", false),
        (&own, "700", &own, "000", false),
        (&own, "700", &own, "200", false),
        (&own, "600", &own, "600", false),
        ("0:0", "700", &own, "600", false),
    ] {
        run(&["chown", folders, &folder]);
        run(&["chown", files, &file]);
        run(&["chmod", folder_mode, &folder]);
        run(&["chmod", mode, &file]);
        let case = format!("{folders} {folder_mode}, {files} {mode}");
        let (program, words) = nobody.reads(&file);
        let read = Command::new(program).args(words).output().unwrap();
        assert_eq!(read.status.success(), found, "{case}: {read:?}");
        sshd.signs_in("nobody");
        signed_in += usize::from(found);
        let log = sshd.said("log");
        assert_eq!(log.matches("Accepted publickey for nobody ").count(), signed_in, "{case}: {log}");
    }
}
