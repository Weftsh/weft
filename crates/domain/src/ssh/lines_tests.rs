//! The attacks here were tried on a real sshd (9.6), and stand as it wrote them, with documentation addresses.

use super::SshLine::{self, Failed, Neither, SignedIn};
use proptest::prelude::*;

const KEY: &str = "SHA256:LPeS6ZroML5KsYBXQ2kOXfLHTkLupFAEUQLQxuk0XX0";

fn failed(from: &str) -> SshLine<'static> {
    Failed { from: from.parse().unwrap() }
}

fn signed_in<'a>(from: &str, user: &'a str, key: Option<&'a str>) -> SshLine<'a> {
    SignedIn { from: from.parse().unwrap(), user, key }
}

#[test]
fn a_wrong_password_and_an_unknown_user_are_failures() {
    for line in [
        "Failed password for root from 203.0.113.7 port 44912 ssh2",
        "error: PAM: Authentication failure for root from 203.0.113.7",
        "Invalid user admin from 203.0.113.7 port 44912",
        "Invalid user  from 203.0.113.7 port 44912",
    ] {
        assert_eq!(SshLine::read(line), failed("203.0.113.7"), "{line}");
    }
}

#[test]
fn an_unknown_user_fails_once_however_often_the_password_is_asked() {
    for line in [
        "Failed password for invalid user admin from 203.0.113.7 port 44912 ssh2",
        "Failed keyboard-interactive/pam for invalid user admin from 203.0.113.7 port 44912 ssh2",
        "Failed password for invalid user  from 203.0.113.7 port 44912 ssh2",
        "error: PAM: Authentication failure for illegal user admin from 203.0.113.7",
        "error: PAM: Authentication failure for illegal user  from 203.0.113.7",
    ] {
        assert_eq!(SshLine::read(line), Neither, "{line}");
    }
}

/// All that a real sshd wrote of one connection with six wrong passwords, `MaxAuthTries` as it comes: 9.2, 9.6 and
/// 10.2 the same, but for pam's own lines.
#[test]
fn each_wrong_password_through_keyboard_interactive_counts_once() {
    let connection = "\
error: PAM: Authentication failure for deploy from 203.0.113.7
error: PAM: Authentication failure for deploy from 203.0.113.7
error: PAM: Authentication failure for deploy from 203.0.113.7
Postponed keyboard-interactive for deploy from 203.0.113.7 port 45152 ssh2 [preauth]
error: PAM: Authentication failure for deploy from 203.0.113.7
Failed keyboard-interactive/pam for deploy from 203.0.113.7 port 45152 ssh2
Postponed keyboard-interactive for deploy from 203.0.113.7 port 45152 ssh2 [preauth]
error: PAM: Authentication failure for deploy from 203.0.113.7
Failed keyboard-interactive/pam for deploy from 203.0.113.7 port 45152 ssh2
Postponed keyboard-interactive for deploy from 203.0.113.7 port 45152 ssh2 [preauth]
error: PAM: Authentication failure for deploy from 203.0.113.7
Failed keyboard-interactive/pam for deploy from 203.0.113.7 port 45152 ssh2
error: maximum authentication attempts exceeded for deploy from 203.0.113.7 port 45152 ssh2 [preauth]
Disconnecting authenticating user deploy 203.0.113.7 port 45152: Too many authentication failures [preauth]";
    let read: Vec<SshLine<'_>> =
        connection.lines().map(SshLine::read).filter(|line| *line != Neither).collect();
    assert_eq!(read, [failed("203.0.113.7"); 6]);
    let first_three: Vec<SshLine<'_>> = connection.lines().take(3).map(SshLine::read).collect();
    assert_eq!(first_three, [failed("203.0.113.7"); 3]);
}

/// All sshd writes of a try at a user that `DenyUsers` names: no `Invalid user` line among them.
#[test]
fn a_try_at_a_user_who_is_shut_out_is_no_failure() {
    for line in [
        "User backup from 203.0.113.7 not allowed because listed in DenyUsers",
        "User backup from 203.0.113.7 not allowed because not listed in AllowUsers",
        "Failed password for invalid user backup from 203.0.113.7 port 48920 ssh2",
        "error: PAM: Authentication failure for illegal user backup from 203.0.113.7",
        "Connection closed by invalid user backup 203.0.113.7 port 48920 [preauth]",
    ] {
        assert_eq!(SshLine::read(line), Neither, "{line}");
    }
}

#[test]
fn wrong_keys_and_connections_that_end_are_no_failures() {
    for line in [
        "",
        "Failed publickey for root from 203.0.113.7 port 22022 ssh2: RSA SHA256:LPeS6ZroML5KsYBXQ2kOXfLHTkLupFAEUQLQxuk0XX0",
        "Failed none for root from 203.0.113.7 port 22022 ssh2",
        "Partial publickey for root from 203.0.113.7 port 22022 ssh2",
        "Postponed keyboard-interactive for root from 203.0.113.7 port 22022 ssh2 [preauth]",
        "Connection closed by authenticating user root 203.0.113.7 port 22022 [preauth]",
        "error: maximum authentication attempts exceeded for root from 203.0.113.7 port 22022 ssh2 [preauth]",
        "Disconnecting authenticating user root 203.0.113.7 port 22022: Too many authentication failures [preauth]",
        "error: PAM: Module is unknown for root from 203.0.113.7",
        "PAM: Authentication failure for root from 203.0.113.7",
    ] {
        assert_eq!(SshLine::read(line), Neither, "{line}");
    }
}

#[test]
fn a_sign_in_that_worked_says_who_and_with_which_key() {
    let by_key = format!("Accepted publickey for deploy from 203.0.113.7 port 46566 ssh2: ED25519 {KEY}");
    assert_eq!(SshLine::read(&by_key), signed_in("203.0.113.7", "deploy", Some(KEY)));
    let said_more = format!("{by_key}, and more");
    assert_eq!(SshLine::read(&said_more), signed_in("203.0.113.7", "deploy", Some(KEY)));
    for line in [
        "Accepted password for deploy from 203.0.113.7 port 57652 ssh2",
        "Accepted keyboard-interactive/pam for deploy from 203.0.113.7 port 57652 ssh2",
        "Accepted publickey for deploy from 203.0.113.7 port 57652 ssh2: RSA MD5:16:27:ac:a5:76:28:2d:36",
        "Accepted publickey for deploy from 203.0.113.7 port 57652 ssh2: RSA SHA256:short",
    ] {
        assert_eq!(SshLine::read(line), signed_in("203.0.113.7", "deploy", None), "{line}");
    }
}

/// A certificate's own name is whatever its maker wrote, another address among it.
#[test]
fn a_certificate_signs_in_without_a_fingerprint() {
    for name in ["laptop", "id from 198.51.100.9 port 1 ssh2: ED25519 SHA256:x"] {
        let line = format!(
            "Accepted publickey for deploy from 203.0.113.7 port 46576 ssh2: ED25519-CERT {KEY} ID {name} (serial 7) CA ED25519 {KEY}"
        );
        assert_eq!(SshLine::read(&line), signed_in("203.0.113.7", "deploy", None), "{line}");
    }
    let bare = format!("Accepted publickey for deploy from 203.0.113.7 port 46576 ssh2: ED25519-CERT {KEY}");
    assert_eq!(SshLine::read(&bare), signed_in("203.0.113.7", "deploy", None));
}

#[test]
fn a_user_name_never_names_another_address() {
    for name in [
        "x from 198.51.100.9 port 1 ssh2",
        "x from 198.51.100.9 port 1",
        " from 198.51.100.9 port 1",
        "Failed password for root from 198.51.100.9 port 22 ssh2",
        "Invalid user root from 198.51.100.9 port 22",
        "Accepted password for root from 198.51.100.9 port 22 ssh2",
        "bob from",
        "from",
        "port",
        "   ",
    ] {
        let line = format!("Invalid user {name} from 203.0.113.7 port 57692");
        assert_eq!(SshLine::read(&line), failed("203.0.113.7"), "{line}");
        let line = format!("Failed password for {name} from 203.0.113.7 port 57692 ssh2");
        assert_eq!(SshLine::read(&line), failed("203.0.113.7"), "{line}");
        let line = format!("error: PAM: Authentication failure for {name} from 203.0.113.7");
        assert_eq!(SshLine::read(&line), failed("203.0.113.7"), "{line}");
        let line = format!("error: PAM: Authentication failure for illegal user {name} from 203.0.113.7");
        assert_eq!(SshLine::read(&line), Neither, "{line}");
        let line = format!("error: PAM: Authentication failure for {name} from UNKNOWN");
        assert_eq!(SshLine::read(&line), Neither, "{line}");
        let line = format!("Invalid user {name} from UNKNOWN port 65535");
        assert_eq!(SshLine::read(&line), Neither, "{line}");
    }
}

#[test]
fn what_is_no_address_or_no_end_of_a_line_is_neither() {
    for end in [
        "from UNKNOWN port 65535 ssh2",
        "from host.example.com port 22 ssh2",
        "from fe80::1%eth0 port 22 ssh2",
        "from 203.0.113.7 port 65536 ssh2",
        "from 203.0.113.7 port +22 ssh2",
        "from 203.0.113.7 port  ssh2",
        "from 203.0.113.7 ssh2",
        "from 203.0.113.7 port 22 ssh2 [preauth]",
        "from 203.0.113.7 port 22 ssh1",
    ] {
        for start in ["Failed password for root", "Invalid user root", "Accepted password for root"] {
            let line = format!("{start} {end}");
            assert_eq!(SshLine::read(&line), Neither, "{line}");
        }
    }
    assert_eq!(SshLine::read("Accepted password for root from 203.0.113.7 port 22"), Neither);
    for end in [
        "",
        "from ",
        "from UNKNOWN",
        "from host.example.com",
        "from fe80::1%eth0",
        "from 203.0.113.7 ",
        "from 203.0.113.7 port 22",
        "from 203.0.113.7 port 22 ssh2",
        "from 203.0.113.7 ssh2",
        "from 203.0.113.7 [preauth]",
    ] {
        let line = format!("error: PAM: Authentication failure for root {end}");
        assert_eq!(SshLine::read(&line), Neither, "{line}");
    }
}

#[test]
fn an_ipv4_address_written_as_ipv6_is_ipv4() {
    let read = |address: &str| {
        SshLine::read(&format!("Invalid user x from {address} port 22")) == failed("203.0.113.7")
    };
    assert!(read("::ffff:203.0.113.7"));
    assert!(!read("2001:db8::7"));
    assert_eq!(SshLine::read("Invalid user x from 2001:db8::7 port 22"), failed("2001:db8::7"));
    assert_eq!(
        SshLine::read("Accepted password for root from ::ffff:203.0.113.7 port 22 ssh2"),
        signed_in("203.0.113.7", "root", None)
    );
}

proptest! {
    #[test]
    fn whatever_the_name_the_address_is_the_one_sshd_wrote(name in "(from|port|ssh2|198\\.51\\.100\\.9|1|:|x| ){0,12}|.{0,100}") {
        let line = format!("Invalid user {name} from 203.0.113.7 port 22");
        prop_assert_eq!(SshLine::read(&line), failed("203.0.113.7"));
        let line = format!("error: PAM: Authentication failure for {name} from ::ffff:203.0.113.7");
        prop_assert_eq!(SshLine::read(&line), failed("203.0.113.7"));
    }
}
