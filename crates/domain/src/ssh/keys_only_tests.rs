use super::*;

const NOW: Timestamp = Timestamp::from_millis(1_800_000_000_000);
const DAY: Duration = Duration::from_secs(24 * 60 * 60);
const PRINT: &str = "SHA256:LPeS6ZroML5KsYBXQ2kOXfLHTkLupFAEUQLQxuk0XX0";
/// As `sshd -T` of OpenSSH 9.6 says it on a fresh Ubuntu 24.04.
const FRESH: &str = "port 22\nusepam yes\npermitrootlogin without-password\npubkeyauthentication yes\n\
    passwordauthentication yes\nkbdinteractiveauthentication no\n\
    authorizedkeysfile .ssh/authorized_keys .ssh/authorized_keys2\nauthenticationmethods any\n";

fn fresh_but(is: &str, instead: &str) -> SshdSettings {
    assert!(FRESH.contains(is), "{is}");
    SshdSettings::read(&FRESH.replace(is, instead)).unwrap()
}

#[test]
fn passwords_are_off_only_when_no_way_of_asking_for_one_is_on() {
    assert!(SshdSettings::read(FRESH).unwrap().passwords);
    assert!(!fresh_but("passwordauthentication yes", "passwordauthentication no").passwords);
    let asked = FRESH
        .replace("passwordauthentication yes", "passwordauthentication no")
        .replace("kbdinteractiveauthentication no", "kbdinteractiveauthentication yes");
    assert!(SshdSettings::read(&asked).unwrap().passwords);
    assert_eq!(SshdSettings::read("port 22\npasswordauthentication no\n"), None);
}

#[test]
fn a_key_has_to_do_by_itself() {
    assert!(SshdSettings::read(FRESH).unwrap().keys);
    assert!(!fresh_but("pubkeyauthentication yes", "pubkeyauthentication no").keys);
    let methods = |lists: &str| fresh_but("methods any", &format!("methods {lists}")).keys;
    // A key and then a code asked for by the keyboard: with that off, nobody gets in.
    assert!(!methods("publickey,keyboard-interactive"));
    assert!(methods("publickey,keyboard-interactive publickey"));
    assert!(methods("publickey,publickey"));
}

#[test]
fn root_counts_only_where_sshd_lets_it_in_by_a_key() {
    let root = |says: &str| fresh_but("login without-password", &format!("login {says}")).root_by_key;
    assert!(root("yes") && root("without-password") && root("prohibit-password"));
    assert!(!root("no") && !root("forced-commands-only"));
}

#[test]
fn looks_for_keys_where_sshd_does() {
    let deploy = Account { name: "deploy".into(), id: 1000, group: 1000, home: "/home/deploy".into() };
    let files = |says: &str| fresh_but(".ssh/authorized_keys .ssh/authorized_keys2", says).key_files(&deploy);
    assert_eq!(
        files(".ssh/authorized_keys /etc/keys/%u"),
        ["/home/deploy/.ssh/authorized_keys", "/etc/keys/deploy"]
    );
    assert_eq!(files("%h/keys"), ["/home/deploy/keys"]);
    assert!(files("none").is_empty());
}

#[test]
fn only_sshds_own_line_of_the_last_seven_days_proves_a_sign_in() {
    let message = format!("Accepted publickey for deploy from 203.0.113.7 port 46566 ssh2: ED25519 {PRINT}");
    let line = Logged { program: "sshd", user_id: "0", at: NOW, message: &message };
    let proves = |line: Logged<'_>| line.signed_in_by_key(NOW) == Some(("deploy", PRINT));
    assert!(proves(line));
    assert!(proves(Logged { program: "sshd-session", at: NOW.minus(DAY * 7), ..line }));
    assert!(!proves(Logged { at: NOW.minus(DAY * 7 + Duration::from_millis(1)), ..line }));
    // `logger -t sshd` by anybody, and a program of a user's that calls itself sshd.
    assert!(!proves(Logged { program: "logger", ..line }));
    assert!(!proves(Logged { user_id: "1001", ..line }));
    for message in [
        "Accepted password for deploy from 203.0.113.7 port 46566 ssh2",
        "Failed publickey for deploy from 203.0.113.7 port 46566 ssh2: ED25519 SHA256:LPeS6ZroML5KsYBXQ2kOXfLHTkLupFAEUQLQxuk0XX0",
    ] {
        assert_eq!(Logged { message, ..line }.signed_in_by_key(NOW), None, "{message}");
    }
}

#[test]
fn root_and_whoever_is_in_the_group_sudo_administer_a_server() {
    let sudo = "sudo:x:27:ops,deploy\n";
    let home = |user: &str, passwd: &str| {
        Account::of_an_administrator(user, passwd, sudo).map(|account| account.home)
    };
    let line = |user: &str, group: u32| format!("{user}:x:1000:{group}:A Name,,,:/home/{user}:/bin/bash\n");
    assert_eq!(home("root", "root:x:0:0:root:/root:/bin/bash\n").as_deref(), Some("/root"));
    assert_eq!(home("deploy", &line("deploy", 1000)).as_deref(), Some("/home/deploy"));
    assert_eq!(home("own", &line("own", 27)).as_deref(), Some("/home/own"), "its own group");
    assert_eq!(home("dep", &line("dep", 1000)), None);
    assert_eq!(home("1000", &line("deploy", 1000)), None, "found by its number");
    assert_eq!(home("deploy", ""), None);
    // Their key may still open a tunnel, and gives them no shell to administer it from.
    for shell in ["/usr/sbin/nologin", "/bin/false"] {
        assert_eq!(home("deploy", &format!("deploy:x:1000:1000::/home/deploy:{shell}\n")), None, "{shell}");
    }
    assert!(home("deploy", "deploy:x:1000:1000::/home/deploy:\n").is_some(), "no shell named is /bin/sh");
    assert!(Account::of_an_administrator("deploy", &line("deploy", 1000), "").is_none(), "no such group");
}

/// The key `AAAA1` has the fingerprint `print AAAA1`. Its kind is in it, as in a real one.
fn lets_in_1(text: &str) -> bool {
    lets_in(text, "print AAAA1", &|kind, key| (kind != "ssh-dss").then(|| format!("print {key}")))
}

/// What a real sshd says to such lines: `authorized_keys_tests.rs` of the adapter runc.
#[test]
fn a_key_lets_somebody_in_only_while_it_is_there_for_good_and_is_not_wefts() {
    for there in [
        "ssh-ed25519 AAAA1",
        "# mine\n\nssh-ed25519 AAAA2 other\n \tecdsa-sha2-nistp256 \t AAAA1 me@laptop",
        "from=\"203.0.113.*,10.0.0.0/8\",no-pty\tssh-rsa AAAA1 me",
        "environment=\"SAID=a \\\"command=\\\" b\" sk-ssh-ed25519@openssh.com AAAA1 me",
        "Restrict,PTY,X11-Forwarding,no-touch-required  ssh-ed25519 AAAA1 me",
        "#ssh-ed25519 AAAA1 before\nssh-ed25519 AAAA1 me",
    ] {
        assert!(lets_in_1(there), "{there}");
    }
    for not in [
        "",
        "ssh-ed25519 AAAA2 AAAA1",
        "ssh-ed25519 AAAA1 weft@srv_1",
        "ssh-ed25519 AAAA1 me@laptop\nssh-ed25519 AAAA1 weft@srv_1",
        // As cloud images leave the owner's key at root: it signs in, and says to use another name.
        "no-pty,Command=\"echo 'Please login as the user \\\"ubuntu\\\"';sleep 10\" ssh-ed25519 AAAA1 me",
        "expiry-time=\"20270101\" ssh-ed25519 AAAA1 me",
        "cert-authority ssh-ed25519 AAAA1 me",
        "ssh-dss AAAA1 a kind the key is not",
    ] {
        assert!(!lets_in_1(not), "{not}");
    }
}

#[test]
fn a_line_that_somebody_put_out_of_use_lets_nobody_in() {
    for before in [
        "#",
        "# ",
        "  # ",
        "#\t",
        "#disabled: ",
        "# 2026-12-01 ",
        "REVOKED ",
        "// ",
        "; ",
        "- ",
        "no-restrict ",
        "no-ptyy ",
        "from ",
        "from=203.0.113.7 ",
        "from=\"203.0.113.7 ",
        "from=\"203.0.113.7\"x ",
        "from=\"203.0.113.7\",from=\"203.0.113.8\" ",
        "environment=\"no name\" ",
        "environment=\"=a\" ",
        "no-pty=\"yes\" ",
        "no-pty, no-user-rc ",
        "no-pty bogus ",
        "\u{a0}",
        "\u{b}",
        // sshd takes these three, with an option that is empty: a refusal too many does no harm.
        "no-pty, ",
        ",no-pty ",
        "no-pty,,no-user-rc ",
    ] {
        let line = format!("{before}ssh-ed25519 AAAA1 me");
        assert!(!lets_in_1(&line), "{line:?}");
    }
}

#[test]
fn finds_the_lines_that_turn_passwords_on() {
    let config = "# PasswordAuthentication yes\nPasswordAuthentication no\n\tpasswordauthentication=yes\n\
                  ChallengeResponseAuthentication yes\nUsePAM yes\nMatch User bob\n PasswordAuthentication yes\n";
    let found = [
        (3, "passwordauthentication=yes", false),
        (4, "ChallengeResponseAuthentication yes", false),
        (7, "PasswordAuthentication yes", true),
    ];
    assert_eq!(turning_on(config), found);
    assert!(turning_on(KEYS_ONLY).is_empty());
    assert!(includes_drop_ins("Include /etc/ssh/sshd_config.d/*.conf\n"));
    assert!(!includes_drop_ins("#Include /etc/ssh/sshd_config.d/*.conf\nPort 22\n"));
}

/// Each as a real sshd of Ubuntu's took it, or refused with "bad ownership or modes".
#[test]
fn a_file_counts_only_while_nobody_but_its_user_and_root_may_change_it() {
    let deploy = Account { name: "deploy".into(), id: 1000, group: 1000, home: "/home/deploy".into() };
    let may = |owner, group, mode, line: &str| deploy.alone_changes(Kept { owner, group, mode }, line);
    let own = "deploy:x:1000:\n";
    assert!(may(1000, 1000, 0o100_600, own) && may(0, 0, 0o100_644, own) && may(1000, 1000, 0o40_755, ""));
    assert!(may(1000, 1000, 0o100_664, own) && may(1000, 1000, 0o40_775, "deploy:x:1000:deploy"));
    assert!(!may(1001, 1000, 0o100_600, own), "another user's");
    assert!(!may(1000, 1000, 0o100_646, own), "for all to change");
    assert!(!may(1000, 0, 0o100_664, own), "for another group to change");
    for group in ["deploy:x:1000:guest", "deploy:x:1000:deploy,guest", "staff:x:1000:", ""] {
        assert!(!may(1000, 1000, 0o100_664, group), "{group}");
    }
}
