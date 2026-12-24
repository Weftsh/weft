//! `install/self-host.sh rotate-secret-key`: the control plane's secret key changed in one command (decision 0176),
//! which must never leave a value under a key no control plane holds, nor a key where `ps` or a log could see it.

use std::os::unix::fs::PermissionsExt;
use std::process::Command;

use weft_testkit::TempDir;

use super::{SELF_HOST, in_self_host, said};

fn script() -> String {
    std::fs::read_to_string(SELF_HOST).unwrap()
}

/// From `start` to the end of the script.
fn from<'a>(script: &'a str, start: &str) -> &'a str {
    &script[in_self_host(script, start)..]
}

/// A release before the change cannot say where it stands, and started on the new key it would open none of the values
/// sealed under the old one: the script asks first, and changes nothing when it gets no answer.
#[test]
fn changes_the_secret_key_only_on_a_control_plane_that_can_say_where_the_change_stands() {
    let script = script();
    let rotate = from(&script, "rotate_secret_key() {");
    let asked = in_self_host(rotate, "key_status >/dev/null 2>&1 || fail");
    assert!(asked < in_self_host(rotate, "write_secret_keys \"$new\" \"$key\""), "{rotate}");
    assert!(from(&script, "key_status() {").contains("cli secret-key status"), "asked of the control plane");
}

/// The key before goes only from the branch where the control plane said nothing is left under it; any other answer
/// leaves the old key beside the new one, so nothing that still needs it is cut off.
#[test]
fn keeps_the_key_before_until_the_control_plane_says_nothing_is_left_under_it() {
    let script = script();
    let rotate = from(&script, "rotate_secret_key() {");
    let decided = rotate.rfind("    *'\"may_end\":true'*)\n").unwrap();
    let otherwise = decided + in_self_host(&rotate[decided..], "\n    *)\n");
    let ended = in_self_host(rotate, "write_secret_keys \"$(kept WEFT_SECRET_KEY)\" ''");
    assert!(decided < ended && ended < otherwise, "{rotate}");
    assert_eq!(rotate.matches("write_secret_keys ").count(), 2, "the switch and the end, and nothing else");
}

/// The keys reach only `echo`, a shell builtin, writing a file that is root's alone from the moment it is made, and
/// put in place whole.
#[test]
fn writes_the_secret_keys_for_root_alone_and_never_on_a_command_line() {
    let script = script();
    let writing = from(&script, "write_secret_keys() {");
    let writing = &writing[..in_self_host(writing, "\n}\n")];
    assert!(in_self_host(writing, "umask 077") < in_self_host(writing, "echo \"WEFT_SECRET_KEY=$key\""));
    assert!(writing.contains("mv \"$env_file.new\" \"$env_file\""), "put in place whole");
    // From here on `$key` is a secret one; before, it is Weft's public release key (`release_key`).
    let secret = from(&script, "write_secret_keys() {");
    assert!(secret.contains("rotate_secret_key() {") && !secret.contains("release_key"));
    for line in secret.lines().filter(|l| ["$key", "$new", "$before", "$next"].iter().any(|v| l.contains(v)))
    {
        let line = line.trim();
        let kept = line.starts_with("echo \"WEFT_SECRET_KEY=$key\"")
            || line.starts_with("if [ -n \"$before\" ]; then echo \"WEFT_SECRET_KEY_BEFORE=$before\"; fi")
            || line.starts_with("local key=\"$1\" before=\"$2\"")
            || line.starts_with("if [ -z \"$token\" ] || [ -z \"$listen\" ] || [ -z \"$key\" ]; then")
            || line.starts_with("[ -z \"$next\" ] || [ -z \"$before\" ] || fail")
            || line.starts_with("if [ -z \"$before\" ]; then")
            || line.starts_with("write_secret_keys \"$new\" \"$key\"");
        assert!(kept, "a secret key where `ps` or a log could see it: {line}");
    }
}

/// The settings rewritten as a change switches and as it ends: every other line where it was (a last one without its
/// newline too), the key before beside the key, no next key, and the file root's alone.
#[test]
fn rewrites_the_secret_keys_and_keeps_every_other_setting_where_it_was() {
    let script = script();
    let function = from(&script, "write_secret_keys() {");
    let function = &function[..in_self_host(function, "\n}\n") + 3];
    let dir = TempDir::new("self-host-secret-keys");
    let settings = dir.path().join("control-plane.env");
    std::fs::write(
        &settings,
        "# Weft's control plane\nWEFT_TOKEN=t\nWEFT_SECRET_KEY=old\nWEFT_SECRET_KEY_NEXT=next\nWEFT_LISTEN=0.0.0.0:4700\n\
         # a line of my own\nMY_NOTE=kept",
    )
    .unwrap();
    std::fs::set_permissions(&settings, std::fs::Permissions::from_mode(0o644)).unwrap();
    let write = |key: &str, before: &str| {
        let body = format!(
            "set -euo pipefail\nenv_file='{}'\n{function}write_secret_keys \"$0\" \"$1\"\n",
            settings.display()
        );
        let out = Command::new("bash")
            .env("LC_ALL", "C")
            .arg("-c")
            .arg(body)
            .arg(key)
            .arg(before)
            .output()
            .unwrap();
        assert!(out.status.success(), "{}", said(&out));
        let mode = std::fs::metadata(&settings).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600, "readable by root alone");
        std::fs::read_to_string(&settings).unwrap()
    };
    assert_eq!(
        write("new", "old"),
        "# Weft's control plane\nWEFT_TOKEN=t\nWEFT_SECRET_KEY=new\nWEFT_SECRET_KEY_BEFORE=old\nWEFT_LISTEN=0.0.0.0:4700\n\
         # a line of my own\nMY_NOTE=kept\n"
    );
    assert_eq!(
        write("new", ""),
        "# Weft's control plane\nWEFT_TOKEN=t\nWEFT_SECRET_KEY=new\nWEFT_LISTEN=0.0.0.0:4700\n# a line of my own\nMY_NOTE=kept\n"
    );
}

/// Runs self-host's own install of its server's agent, the control plane and the install script stood in for: what the
/// install script is told of where the internet reaches the server, `address` being the operator's `WEFT_ADDRESS`.
fn told_the_install(address: Option<&str>) -> String {
    let script = script();
    let function = |name: &str| {
        let found = from(&script, name);
        &found[..in_self_host(found, "\n}\n") + 3]
    };
    let dir = TempDir::new("self-host-told");
    std::fs::write(dir.path().join("server"), "srv_1\n").unwrap();
    let body = format!(
        "set -euo pipefail\n{}{}api=http://127.0.0.1:1 token=t address=10.0.0.5\nsay() {{ :; }}\nfail() {{ exit 1; }}\n\
         cli() {{ echo '[{{\"id\":\"srv_1\",\"status\":\"online\"}}]'; }}\n\
         weft() {{ echo 'echo \"$WEFT_PUBLIC_ADDRESS\"'; }}\ninstall_this_server\n",
        function("told_address() {"),
        function("install_this_server() {").replace("/etc/weft", dir.path().to_str().unwrap()),
    );
    let mut bash = Command::new("bash");
    bash.env("LC_ALL", "C").arg("-c").arg(body).env_remove("WEFT_ADDRESS").env_remove("WEFT_PUBLIC_ADDRESS");
    if let Some(address) = address {
        bash.env("WEFT_ADDRESS", address);
    }
    let out = bash.output().unwrap();
    assert!(out.status.success(), "{}", said(&out));
    String::from_utf8_lossy(&out.stdout).trim_end().to_owned()
}

/// Behind NAT the agent finds a private address alone, so its server's apps had no name in DNS although its operator had
/// said where it is reached. A name in `WEFT_ADDRESS` worked for everything else, and would keep the agent from starting.
#[test]
fn tells_its_servers_agent_the_public_address_the_operator_gave() {
    assert_eq!(told_the_install(Some("95.217.0.50")), "95.217.0.50");
    assert_eq!(told_the_install(Some("2a01:4f9::50")), "2a01:4f9::50");
    for unsaid in [None, Some(""), Some("weft.example.com"), Some("cafe.de:80")] {
        assert_eq!(told_the_install(unsaid), "", "{unsaid:?}");
    }
}

/// What self-host prints when it is done, with the domains this run settled on.
fn last_words(domain: &str, previews_domain: &str) -> String {
    let script = script();
    let words = from(&script, "  cat <<DONE\n");
    let words = &words[..in_self_host(words, "\nDONE\n") + "\nDONE\n".len()];
    let out = Command::new("bash")
        .env("LC_ALL", "C")
        .args(["-euo", "pipefail", "-c", words])
        .env("domain", domain)
        .env("previews_domain", previews_domain)
        .envs([
            ("version", "1.2.3"),
            ("public_url", "http://203.0.113.9:4700"),
            ("env_file", "/etc/weft/env"),
        ])
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", said(&out));
    String::from_utf8(out.stdout).unwrap()
}

/// The installer's last words named `<project>.<domain>`, where no app has answered since decision 0195.
#[test]
fn ends_with_the_addresses_apps_answer_at() {
    let words = last_words("apps.example.com", "example-previews.dev");
    assert!(words.contains("http://<project>-<scope>.apps.example.com\n"), "{words}");
    assert!(words.contains("http://<branch>--<project>-<scope>.example-previews.dev\n"), "{words}");
    assert!(words.contains("weft projects get <project>"), "says where to read the address: {words}");
}
