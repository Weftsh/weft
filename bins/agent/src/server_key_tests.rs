use std::os::unix::fs::PermissionsExt;

use weft_testkit::{TempDir, traced};

use super::*;
use crate::kept_file::tests::{unreadable, warned_of};

const OLD: &str = "wsa1.team_a.srv_1.00aa";
const NEW: &str = "wsa1.team_a.srv_1.00bb";

#[test]
fn starts_with_the_installs_key_until_a_newer_one_is_kept() {
    let dir = TempDir::new("server-key-start");
    assert_eq!(ServerKey::at_start(dir.path(), OLD).bearer(), format!("Bearer {OLD}"));
    std::fs::write(dir.path().join(FILE), format!("{NEW}\n")).unwrap();
    assert_eq!(ServerKey::at_start(dir.path(), OLD).bearer(), format!("Bearer {NEW}"));
    std::fs::write(dir.path().join(FILE), "").unwrap();
    assert_eq!(ServerKey::at_start(dir.path(), OLD).bearer(), format!("Bearer {OLD}"), "an empty file");
}

#[test]
fn keeps_a_handed_key_for_itself_alone_and_uses_it_from_then_on() {
    let dir = TempDir::new("server-key-handed");
    let key = ServerKey::at_start(dir.path(), OLD);
    std::fs::write(dir.path().join("server-key.partial"), "left by a stop").unwrap();
    std::fs::set_permissions(dir.path().join("server-key.partial"), std::fs::Permissions::from_mode(0o644))
        .unwrap();
    key.handed(NEW);
    assert_eq!(key.bearer(), format!("Bearer {NEW}"));
    let file = dir.path().join(FILE);
    assert_eq!(std::fs::read_to_string(&file).unwrap(), NEW);
    assert_eq!(std::fs::metadata(&file).unwrap().permissions().mode() & 0o777, 0o600, "the agent's alone");
    assert!(!dir.path().join("server-key.partial").exists());
    assert_eq!(ServerKey::at_start(dir.path(), OLD).bearer(), format!("Bearer {NEW}"), "and after a restart");
}

#[test]
fn goes_on_with_the_key_it_has_when_it_cannot_keep_the_new_one() {
    let dir = TempDir::new("server-key-unkept");
    let not_a_folder = dir.path().join("file");
    std::fs::write(&not_a_folder, "").unwrap();
    let key = ServerKey::at_start(&not_a_folder, OLD);
    key.handed(NEW);
    assert_eq!(key.bearer(), format!("Bearer {OLD}"), "a key a restart would lose is not used");
}

#[test]
fn takes_no_key_that_names_another_server_or_team_or_is_no_key() {
    let dir = TempDir::new("server-key-other");
    let key = ServerKey::at_start(dir.path(), OLD);
    for other in ["wsa1.team_a.srv_2.00bb", "wsa1.team_b.srv_1.00bb", "wsa1.team_a.srv_1", "anything", ""] {
        key.handed(other);
        assert_eq!(key.bearer(), format!("Bearer {OLD}"), "{other:?}");
    }
    assert!(!dir.path().join(FILE).exists(), "nothing kept");
    let operators = ServerKey::at_start(dir.path(), "an operator's agent token");
    operators.handed(NEW);
    assert_eq!(operators.bearer(), "Bearer an operator's agent token", "a token that names no server");
}

const INSTALL: &str = "wse1.team_a.srv_1.5.00cc";

/// An install key (decision 0180) is answered with the server's own key, which takes its place for good.
#[test]
fn takes_its_own_key_in_place_of_the_install_key_it_started_with() {
    let dir = TempDir::new("server-key-install");
    let key = ServerKey::at_start(dir.path(), INSTALL);
    for other in ["wsa1.team_a.srv_2.00bb", "wsa1.team_b.srv_1.00bb", "wse1.team_a.srv_1.6.00dd"] {
        key.handed(other);
        assert_eq!(key.bearer(), format!("Bearer {INSTALL}"), "{other:?}");
    }
    key.handed(NEW);
    assert_eq!(key.bearer(), format!("Bearer {NEW}"));
    assert_eq!(
        ServerKey::at_start(dir.path(), INSTALL).bearer(),
        format!("Bearer {NEW}"),
        "and after a restart"
    );
}

/// A server's own key is never given up for an install key, which would stop working once the own key is used.
#[test]
fn never_takes_an_install_key_in_place_of_its_own() {
    let dir = TempDir::new("server-key-own");
    let key = ServerKey::at_start(dir.path(), OLD);
    key.handed(INSTALL);
    assert_eq!(key.bearer(), format!("Bearer {OLD}"));
    assert!(!dir.path().join(FILE).exists(), "nothing kept");
}

#[test]
fn takes_the_key_an_answer_hands_over_and_nothing_from_one_that_hands_none() {
    let dir = TempDir::new("server-key-heard");
    let key = ServerKey::at_start(dir.path(), OLD);
    key.heard(&ureq::http::HeaderMap::new());
    assert_eq!(key.bearer(), format!("Bearer {OLD}"));
    let mut headers = ureq::http::HeaderMap::new();
    headers.insert(weft_contracts::SERVER_KEY_HEADER, NEW.parse().unwrap());
    key.heard(&headers);
    assert_eq!(key.bearer(), format!("Bearer {NEW}"));
}

#[test]
fn is_the_file_a_new_install_removes() {
    let server = weft_domain::ServerId::parse("srv_1").unwrap();
    let settings = weft_application::InstallSettings {
        server: &server,
        control_plane: "https://cp.example.com",
        agent_token: OLD,
        releases: "https://github.com/weftsh/weft/releases/download",
        version: "0.1.0",
        release_key: None,
        locked_down: false,
    };
    let script = weft_application::install_script(&settings).unwrap();
    assert!(script.contains("WEFT_DATA_DIR=/var/lib/weft\n"));
    // The call key goes with it, so the install's key binds the one this agent makes next (decision 0181).
    let removes = format!("rm -f /var/lib/weft/{FILE} /var/lib/weft/{}\n", crate::call_signing::FILE);
    assert!(script.contains(&removes), "so the install's key wins");
}

/// A control plane that answers `calls` calls, the first handing `handed` over, and keeps what each was signed with.
fn control_plane(calls: usize, handed: &str) -> (String, std::thread::JoinHandle<Vec<String>>) {
    use std::io::{BufRead, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let handed = handed.to_owned();
    let answering = std::thread::spawn(move || {
        let mut signed = Vec::new();
        for call in 0..calls {
            let (stream, _) = listener.accept().unwrap();
            let mut reader = std::io::BufReader::new(stream.try_clone().unwrap());
            let mut line = String::new();
            while reader.read_line(&mut line).unwrap() > 2 {
                if let Some(bearer) = line.strip_prefix("authorization: ") {
                    signed.push(bearer.trim().to_owned());
                }
                line.clear();
            }
            let hands = if call == 0 {
                format!("{}: {handed}\r\n", weft_contracts::SERVER_KEY_HEADER)
            } else {
                String::new()
            };
            let body = r#"{"code":"not_found","message":"no bucket"}"#;
            let head = format!(
                "HTTP/1.1 404 X\r\n{hands}Content-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            );
            let mut stream = stream;
            stream.write_all(head.as_bytes()).unwrap();
            stream.write_all(body.as_bytes()).unwrap();
        }
        signed
    });
    (url, answering)
}

#[test]
fn every_call_after_the_one_a_key_is_handed_in_is_made_with_it() {
    let dir = TempDir::new("server-key-client");
    let (url, answering) = control_plane(3, NEW);
    let client = crate::client::Client::new(&url, OLD, "srv_1", (None, None), None, dir.path());
    let other = client.clone();
    for calling in [&client, &other, &client] {
        assert!(calling.storage().is_err(), "the stand-in has no bucket");
    }
    let signed = answering.join().unwrap();
    assert_eq!(signed, [format!("Bearer {OLD}"), format!("Bearer {NEW}"), format!("Bearer {NEW}")]);
    assert_eq!(std::fs::read_to_string(dir.path().join(FILE)).unwrap(), NEW, "kept for after a restart");
}

/// The agent's loops call at once, and each answer to an install key hands the server's own key over (decision 0180):
/// none of them fails to keep it, and the kept file is never one another call is still writing, which a stop would
/// leave the agent starting with, its install key spent.
#[test]
fn keeps_a_key_handed_to_many_calls_at_once() {
    for round in 0..50 {
        let dir = TempDir::new(&format!("server-key-at-once-{round}"));
        let key = ServerKey::at_start(dir.path(), INSTALL);
        let barrier = std::sync::Barrier::new(8);
        let failed: Vec<String> = std::thread::scope(|scope| {
            let calls: Vec<_> = (0..8)
                .map(|_| {
                    scope.spawn(|| {
                        barrier.wait();
                        key.take(NEW)
                    })
                })
                .collect();
            calls.into_iter().filter_map(|call| call.join().unwrap().err()).map(|e| e.to_string()).collect()
        });
        assert_eq!(failed, Vec::<String>::new(), "round {round}");
        assert_eq!(std::fs::read_to_string(dir.path().join(FILE)).unwrap(), NEW, "round {round}");
        assert_eq!(key.bearer(), format!("Bearer {NEW}"));
    }
}

#[test]
fn starts_with_the_installs_key_and_says_why_when_the_kept_one_cannot_be_read() {
    let dir = TempDir::new("server-key-unread");
    let file = dir.path().join(FILE);
    unreadable(&file);
    let (key, events) = traced(|| ServerKey::at_start(dir.path(), OLD));
    assert_eq!(key.bearer(), format!("Bearer {OLD}"));
    assert_eq!((warned_of(&events, &file), events.len()), (1, 1), "{events:?}");
    assert!(!format!("{events:?}").contains(OLD), "no key is in the log");

    // One that is no text is read as none, as before, and nothing of it is said.
    std::fs::remove_file(&file).unwrap();
    std::fs::write(&file, [NEW.as_bytes(), &[0xff]].concat()).unwrap();
    let (key, events) = traced(|| ServerKey::at_start(dir.path(), OLD));
    assert_eq!(key.bearer(), format!("Bearer {OLD}"));
    assert!(events.is_empty(), "{events:?}");
}
