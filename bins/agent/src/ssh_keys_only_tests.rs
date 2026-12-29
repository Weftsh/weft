//! The command on a server made of a folder and stand-ins for its programs (`weft_testkit::ssh_server`).

use std::os::unix::fs::{MetadataExt, PermissionsExt};

use weft_testkit::ssh_server::{OWNERS_KEY, OWNERS_PRINT, SshServer, WEFTS_KEY, WEFTS_PRINT};

use super::*;

const HOUR: Duration = Duration::from_secs(3600);
const KEYS: &str = "home/deploy/.ssh/authorized_keys";

/// A connected server where deploy, who may use sudo, signed in an hour ago with the owner's key.
fn proven() -> SshServer {
    let server = SshServer::connected();
    server.write(KEYS, &format!("{OWNERS_KEY} me@laptop\n{WEFTS_KEY}\n"));
    server.signed_in("deploy", OWNERS_PRINT, HOUR);
    server
}

fn asked(server: &SshServer, word: &str) -> Answer {
    SshKeysOnly::under(server.root(), &server.programs()).answer(&[word], true, server.now())
}

fn setting(server: &SshServer) -> Option<String> {
    server.read(KEYS_ONLY_FILE.trim_start_matches('/'))
}

/// Runs `on`, which has to refuse before it touched anything, and answers what it said.
#[track_caller]
fn refused(server: &SshServer) -> String {
    let answer = asked(server, "on");
    assert_eq!((answer.code, setting(server)), (1, None), "{answer:?}");
    assert_eq!(server.tried_and_reloaded(), Vec::<String>::new());
    for step in ["Nothing was changed", "Add your key", "Sign in with it once", "sudo weft-ssh-keys-only on"]
    {
        assert!(answer.said.contains(step), "{step}: {}", answer.said);
    }
    answer.said
}

#[test]
fn turns_passwords_off_after_asking_sshd_and_says_to_try_a_second_connection() {
    let server = proven();
    let answer = asked(&server, "on");
    assert_eq!(answer.code, 0, "{answer:?}");
    assert!(answer.said.starts_with("SSH passwords are off"), "{answer:?}");
    assert!(
        answer.said.contains("Keep this connection open, and try a second one now, as deploy"),
        "{answer:?}"
    );
    assert_eq!(setting(&server).as_deref(), Some(KEYS_ONLY));
    let mode =
        std::fs::metadata(server.at("etc/ssh/sshd_config.d/00-weft-keys-only.conf")).unwrap().permissions();
    assert_eq!(mode.mode() & 0o777, 0o644);
    let once = ["sshd -t (with)", "systemctl try-reload-or-restart ssh.service (with)"];
    assert_eq!(server.tried_and_reloaded(), once);

    let again = asked(&server, "on");
    assert_eq!((again.code, setting(&server).as_deref()), (0, Some(KEYS_ONLY)));
    assert!(again.said.contains("off already"), "{again:?}");
    assert_eq!(server.tried_and_reloaded(), once, "nothing is done twice");
}

/// The folder above the user's own is not sshd's concern, a group of the user's own is the user, as Ubuntu leaves such
/// files, and with `StrictModes` off sshd reads them all.
#[test]
fn a_file_that_others_may_change_counts_where_sshd_reads_it_all_the_same() {
    let server = proven();
    server.set_mode("home", 0o777);
    assert_eq!(asked(&server, "on").code, 0);

    let own = |members: &str| {
        let server = proven();
        let group = std::fs::metadata(server.at(KEYS)).unwrap().gid();
        server.write("etc/group", &format!("sudo:x:27:ops,deploy\ndeploy:x:{group}:{members}\n"));
        for file in [KEYS, "home/deploy/.ssh", "home/deploy"] {
            server.set_mode(file, 0o775);
        }
        server
    };
    assert_eq!(asked(&own(""), "on").code, 0);
    refused(&own("deploy,guest"));

    let server = proven();
    server.set_mode(KEYS, 0o666);
    server.write("etc/ssh/sshd_config", "Include /etc/ssh/sshd_config.d/*.conf\nStrictModes no\n");
    assert_eq!(asked(&server, "on").code, 0);
}

/// Weft signs in with its own key to install, and gives it up a minute later: the owner would be locked out.
#[test]
fn wefts_own_key_is_no_proof() {
    let server = SshServer::connected();
    server.write(KEYS, &format!("{OWNERS_KEY} me@laptop\n{WEFTS_KEY}\n"));
    server.signed_in("deploy", WEFTS_PRINT, HOUR);
    assert!(refused(&server).contains("Weft's own key"));
}

#[test]
fn a_sign_in_that_proves_nothing_is_no_proof() {
    let with = |change: &dyn Fn(&SshServer)| {
        let server = SshServer::connected();
        server.write(KEYS, &format!("{OWNERS_KEY} me@laptop\n"));
        server.write("root/.ssh/authorized_keys", &format!("{OWNERS_KEY} me@laptop\n"));
        server.write("home/guest/.ssh/authorized_keys", &format!("{OWNERS_KEY} me@laptop\n"));
        change(&server);
        refused(&server)
    };
    with(&|_| {});
    with(&|server| server.signed_in("guest", OWNERS_PRINT, HOUR));
    with(&|server| server.signed_in("deploy", OWNERS_PRINT, HOUR * 24 * 7 + HOUR));
    // Another user of the server's writes the line, in sshd's name.
    with(&|server| server.logged("sshd", "1001", "deploy", OWNERS_PRINT, server.now()));
    with(&|server| server.logged("logger", "0", "deploy", OWNERS_PRINT, server.now()));
    with(&|server| {
        server.signed_in("deploy", OWNERS_PRINT, HOUR);
        server.write(KEYS, "");
    });
    // The key signed in, and its owner put it out of use since: sshd passes over both of these lines.
    for before in ["# ", "no-such-option "] {
        with(&|server| {
            server.signed_in("deploy", OWNERS_PRINT, HOUR);
            server.write(KEYS, &format!("{before}{OWNERS_KEY} me@laptop\n"));
        });
    }
    // sshd goes by the first of the user's two files that names the key.
    with(&|server| {
        server.signed_in("deploy", OWNERS_PRINT, HOUR);
        server.write(KEYS, &format!("command=\"uptime\" {OWNERS_KEY} me@laptop"));
        server.write(&format!("{KEYS}2"), &format!("{OWNERS_KEY} me@laptop\n"));
    });
    // sshd reads no keys from a file that others may change, or may put another in the place of.
    for open in [KEYS, "home/deploy/.ssh", "home/deploy"] {
        for others in [0o775, 0o757] {
            with(&|server| {
                server.signed_in("deploy", OWNERS_PRINT, HOUR);
                server.set_mode(open, others);
            });
        }
    }
    let journal = with(&|server| std::fs::remove_file(server.at("journal")).unwrap());
    assert!(journal.contains("The journal, which holds who signed in, cannot be read"), "{journal}");
    let root = with(&|server| {
        server.signed_in("root", OWNERS_PRINT, HOUR);
        server.write("etc/ssh/sshd_config", "PermitRootLogin no\n");
    });
    assert!(root.contains("root (whom sshd lets in by no key now)"), "{root}");
    let keys = with(&|server| {
        server.signed_in("deploy", OWNERS_PRINT, HOUR);
        server.write("etc/ssh/sshd_config", "PubkeyAuthentication no\n");
    });
    assert!(keys.contains("PubkeyAuthentication"), "{keys}");
}

/// sshd reads it as the user, and root, who runs this, can read what they cannot. A real sshd on the same:
/// `crates/adapters/runc/src/authorized_keys_tests.rs`.
#[test]
fn a_key_in_a_file_its_own_user_cannot_read_is_no_proof() {
    let server = proven();
    server.shut(KEYS);
    refused(&server);
    let id = std::fs::metadata(server.root()).unwrap().uid();
    let read = format!("setpriv --reuid={id} --regid=1000 --init-groups cat {}", server.at(KEYS).display());
    assert!(server.read("calls").unwrap().contains(&read));
}

/// A sign-in proves what sshd met then. Whatever was done since to what it goes by, a new sign-in has to prove it.
#[test]
fn a_sign_in_from_before_a_change_of_what_sshd_goes_by_is_no_proof() {
    const LINKED: &str = "home/deploy/.ssh/authorized_keys2";
    let files = [
        KEYS,
        LINKED,
        "etc/passwd",
        "etc/shadow",
        "etc/group",
        "etc/ssh/sshd_config",
        "etc/ssh/sshd_config.d/50-own.conf",
    ];
    let link = |server: &SshServer| std::os::unix::fs::symlink("others", server.at(LINKED)).unwrap();
    let signed_in = || {
        let server = SshServer::connected();
        server.write(KEYS, &format!("{OWNERS_KEY} me@laptop\n"));
        server.write("home/deploy/.ssh/others", "");
        link(&server);
        server.write("etc/shadow", "deploy:!:20000::::::\n");
        server.write("etc/ssh/sshd_config.d/50-own.conf", "AllowUsers deploy\n");
        let at = files.iter().map(|file| server.changed(file)).max().unwrap();
        server.logged("sshd", "0", "deploy", OWNERS_PRINT, at);
        (server, at)
    };
    assert_eq!(asked(&signed_in().0, "on").code, 0);
    for file in files {
        let (server, at) = signed_in();
        while server.changed(file) <= at {
            if file == LINKED {
                std::fs::remove_file(server.at(file)).unwrap();
                link(&server);
            } else {
                server.set_mode(file, 0o644);
            }
        }
        let said = refused(&server);
        assert!(
            said.contains(&format!("deploy signed in with a key, but /{file} was changed after that")),
            "{said}"
        );
    }
}

#[test]
fn reads_past_lines_of_the_journal_that_hold_no_text() {
    let server = SshServer::connected();
    server.write("root/.ssh/authorized_keys", &format!("{OWNERS_KEY} me@laptop\n"));
    let odd = "cut in the mid\n{\"_COMM\":\"sshd\",\"_UID\":\"0\",\"__REALTIME_TIMESTAMP\":\"1\",\"MESSAGE\":[255,1]}\n\
               {\"_COMM\":\"sshd\",\"_UID\":\"0\",\"__REALTIME_TIMESTAMP\":\"1\",\"MESSAGE\":null}\n";
    server.write("journal", odd);
    server.logged("sshd-session", "0", "root", OWNERS_PRINT, server.now());
    assert_eq!(asked(&server, "on").code, 0);
}

#[test]
fn takes_the_setting_away_where_sshd_would_not_start_with_it() {
    let server = proven();
    server.write("refuses", "Bad configuration option: Kbd\n");
    let answer = asked(&server, "on");
    assert_eq!((answer.code, setting(&server)), (1, None));
    assert!(answer.said.contains("Bad configuration option: Kbd"), "{answer:?}");
    assert!(answer.said.contains("SSH is as it was"), "{answer:?}");
    assert_eq!(server.tried_and_reloaded(), ["sshd -t (with)"], "nothing is reloaded");
}

#[test]
fn takes_the_setting_away_where_the_servers_own_settings_win() {
    let reloaded = [
        "sshd -t (with)",
        "systemctl try-reload-or-restart ssh.service (with)",
        "systemctl try-reload-or-restart ssh.service (without)",
    ];
    let server = proven();
    server.write("etc/ssh/sshd_config.d/00-mine.conf", "# mine\nPasswordAuthentication yes\n");
    let answer = asked(&server, "on");
    assert_eq!((answer.code, setting(&server)), (1, None));
    assert!(answer.said.starts_with("SSH passwords are still on"), "{answer:?}");
    assert!(
        answer.said.contains("\n  /etc/ssh/sshd_config.d/00-mine.conf:2: PasswordAuthentication yes\n"),
        "{answer:?}"
    );
    assert!(!answer.said.contains("does not read"), "{answer:?}");
    assert_eq!(server.tried_and_reloaded(), reloaded);

    let server = proven();
    server.write("etc/ssh/sshd_config", "Port 22\n");
    let answer = asked(&server, "on");
    assert_eq!((answer.code, setting(&server)), (1, None));
    assert!(answer.said.contains("No line in /etc/ssh/sshd_config or /etc/ssh/sshd_config.d turns them on"));
    assert!(answer.said.contains("\n  Include /etc/ssh/sshd_config.d/*.conf"), "{answer:?}");
    assert_eq!(server.tried_and_reloaded(), reloaded);
}

#[test]
fn takes_the_setting_away_where_sshd_cannot_be_told_and_says_what_is_left_to_do() {
    let server = proven();
    server.write("reload-fails", "");
    let answer = asked(&server, "on");
    assert_eq!((answer.code, setting(&server)), (1, None));
    assert!(
        answer.said.contains("Weft's setting is taken away again, but sshd could not be told"),
        "{answer:?}"
    );
    assert!(answer.said.contains("sudo systemctl reload ssh"), "{answer:?}");
    assert!(!answer.said.contains("could not be taken away"), "{answer:?}");
}

#[test]
fn off_removes_wefts_setting_alone_and_status_says_which_it_is() {
    let server = proven();
    let mine = "etc/ssh/sshd_config.d/50-mine.conf";
    server.write(mine, "X11Forwarding no\n");
    assert!(asked(&server, "status").said.starts_with("SSH passwords are on.\nWeft's setting is not there"));
    assert_eq!(asked(&server, "on").code, 0);
    let before = server.tried_and_reloaded().len();
    assert!(asked(&server, "status").said.starts_with("SSH passwords are off.\nWeft's setting is there"));
    assert_eq!(server.tried_and_reloaded().len(), before, "status changes nothing");

    let answer = asked(&server, "off");
    assert_eq!((answer.code, setting(&server)), (0, None));
    assert!(answer.said.starts_with("SSH passwords are on."), "{answer:?}");
    assert_eq!(
        server.tried_and_reloaded().split_off(before),
        ["systemctl try-reload-or-restart ssh.service (without)"]
    );
    assert_eq!(server.read(mine).as_deref(), Some("X11Forwarding no\n"));
    let answer = asked(&server, "off");
    assert!(answer.code == 0 && answer.said.contains("Nothing was changed"), "{answer:?}");
    assert_eq!(server.tried_and_reloaded().len(), before + 1);
}

#[test]
fn leaves_a_setting_alone_that_somebody_changed() {
    let server = proven();
    let changed = KEYS_ONLY.replace("PasswordAuthentication no", "PasswordAuthentication yes");
    server.write(KEYS_ONLY_FILE.trim_start_matches('/'), &changed);
    for word in ["on", "off"] {
        let answer = asked(&server, word);
        assert!(answer.code == 1 && answer.said.contains("not as Weft wrote it"), "{answer:?}");
        assert_eq!(setting(&server).as_deref(), Some(changed.as_str()));
    }
    assert_eq!(server.tried_and_reloaded(), Vec::<String>::new());
}

#[test]
fn a_server_weft_made_has_it_already_unless_sshd_says_otherwise() {
    let server = SshServer::connected();
    server.write(MADE_FILE.trim_start_matches('/'), weft_domain::SSH_BY_KEY);
    let answer = asked(&server, "on");
    assert!(answer.code == 0 && answer.said.contains("Weft made this server"), "{answer:?}");
    assert!(asked(&server, "status").said.contains("Weft made this server"));
    assert_eq!((setting(&server), server.tried_and_reloaded()), (None, Vec::new()));
    // Its owner turned them on since: then it is a server like any other, and nobody has proven a key here.
    server.write("etc/ssh/sshd_config.d/00-a.conf", "PasswordAuthentication yes\n");
    refused(&server);
}

#[test]
fn says_for_whom_passwords_stay_on() {
    let server = proven();
    server.write(
        "etc/ssh/sshd_config",
        "Include /etc/ssh/sshd_config.d/*.conf\nMatch User backup\n  PasswordAuthentication yes\n",
    );
    let stays = "names:\n  /etc/ssh/sshd_config:3: PasswordAuthentication yes";
    for word in ["on", "status"] {
        let answer = asked(&server, word);
        assert!(answer.code == 0 && answer.said.contains(stays), "{answer:?}");
    }
}

#[test]
fn answers_root_alone_and_only_the_words_it_knows() {
    let server = proven();
    let on = SshKeysOnly::under(server.root(), &server.programs());
    for word in ["on", "off", "status"] {
        let answer = on.answer(&[word], false, server.now());
        assert_eq!((answer.said.as_str(), answer.code), ("run this as root, or with sudo", 1));
    }
    for words in [&[][..], &["On"], &["--help"], &["on", "off"]] {
        assert_eq!(on.answer(words, true, server.now()), Answer { said: USAGE.to_owned(), code: 2 });
    }
    assert_eq!(server.read("calls"), None, "nothing was asked");
}
