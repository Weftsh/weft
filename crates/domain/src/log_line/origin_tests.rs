use proptest::prelude::*;

use super::*;
use crate::Timestamp;
use crate::log_line::{FieldValue, Level, LogLine};

/// What must never leave, all made up: an email address, an IP address, a URL, a host's name, two keys, and a plain word.
const PRIVATE: [&str; 7] = [
    "ada@example.com",
    "203.0.113.7",
    "https://ada.example/x",
    "db.ada.example",
    "ghp_madeup0123",
    "00112233445566778899aabbccddeeff",
    "zebrafinch",
];

fn module(program: Program, module: &str) -> Option<String> {
    Origin::of_server(program, module, "0.1.11").map(|origin| origin.module().to_owned())
}

fn release(release: &str) -> String {
    Origin::of_server(Program::Agent, "weft_agent", release).unwrap().release().to_owned()
}

/// All that leaves of a line of the agent's.
fn left(release: &str, message: &str, name: &str, value: &str) -> String {
    let line = LogLine {
        at: Timestamp::from_millis(1_766_000_000_000),
        level: Level::Warn,
        origin: Origin::of_server(Program::Agent, "weft_agent::jobs", release).unwrap(),
        request_id: None,
        message: message.to_owned(),
        fields: vec![(name.to_owned(), FieldValue::Text(value.to_owned()))],
    };
    format!("{:?}", line.leaving())
}

#[test]
fn a_module_of_a_crate_on_its_programs_list_passes() {
    let agents = [
        "weft_agent",
        "weft_agent::jobs::claimed_2",
        "weft_adapter_buildah::build",
        "weft_adapter_runc",
        "weft_application::autoscaling",
    ];
    for name in agents {
        assert_eq!(module(Program::Agent, name).as_deref(), Some(name));
        assert_eq!(module(Program::Router, name), None, "{name} is not the router's");
    }
    assert_eq!(module(Program::Router, "weft_router::proxy").as_deref(), Some("weft_router::proxy"));
    assert_eq!(module(Program::Agent, "weft_router::proxy"), None);
}

#[test]
fn no_line_is_made_of_any_other_module() {
    let none = [
        "",
        "::",
        "weft_zebrafinch",
        "weft_agent_x::y",
        "weft_agen",
        "sqlx::query",
        " weft_agent",
        "weft_agent::",
        "weft_agent::::y",
        "weft_agent:y",
        "weft_agent:::y",
        "weft_agent::a b",
        "weft_agent::é",
        "weft_agent::y\n",
        "weft_agent::fe80::1",
        "weft_control_plane::errors",
    ];
    for name in none {
        for program in [Program::Agent, Program::Router, Program::ControlPlane] {
            assert_eq!(module(program, name), None, "{name:?} from {program:?}");
        }
    }
}

#[test]
fn a_module_is_200_characters_at_most() {
    let of = |length: usize| format!("weft_agent{}", "::a_name_of9".repeat(20)).split_at(length).0.to_owned();
    assert!(module(Program::Agent, &of(200)).is_some());
    assert_eq!(module(Program::Agent, &of(201)), None);
}

#[test]
fn a_release_is_three_numbers_and_a_candidates_or_unknown() {
    for known in ["0.1.11", "0.2.0-rc.1", "0.0.0", "99999.99999.99999-rc.99999"] {
        assert_eq!(release(known), known);
    }
    let unknown = [
        "",
        "0.1",
        "0.1.2.3",
        "0..1",
        "100000.0.0",
        "0.1.11-rc.",
        "0.1.11-rc.123456",
        "0.1.11-rc.1-rc.2",
        "0.1.11-beta.1",
        "0.1.11+00aa11bb22cc",
        "v0.1.11",
        "0.1.11 ",
        "0.1.١",
    ];
    for other in unknown {
        assert_eq!(release(other), "unknown", "{other:?}");
    }
}

#[test]
fn nothing_private_leaves_as_the_module_or_the_release() {
    for private in PRIVATE {
        for program in [Program::Agent, Program::Router] {
            assert_eq!(module(program, private), None);
        }
        let line = left(private, "failed", "status", "ready");
        assert!(line.contains("unknown") && !line.contains(private), "{line}");
        // After the crate's name a plain word passes, as in a message (decision 0252).
        if private != "zebrafinch" {
            assert_eq!(module(Program::Agent, &format!("weft_agent::{private}")), None);
        }
    }
}

#[test]
fn nothing_private_leaves_in_the_text_of_a_servers_line() {
    for private in PRIVATE {
        for name in ["reason", "why", "host", "path", "zebrafinch"] {
            let line = left("0.1.11", "failed", name, private);
            assert!(!line.contains(private) && !line.contains(name), "{line}");
        }
        let quoted = left("0.1.11", &format!("no app \"{private}\" here"), "status", "ready");
        assert!(quoted.contains("no app [quoted] here") && !quoted.contains(private), "{quoted}");
        if private != "zebrafinch" {
            let error = left("0.1.11", "failed", "error", &format!("could not reach {private}"));
            assert!(error.contains("could not reach [") && !error.contains(private), "{error}");
        }
    }
}

proptest! {
    /// Whatever a server sends as the two, only names as Rust has them and the characters of a release leave.
    #[test]
    fn only_a_modules_names_and_a_releases_characters_ever_leave(
        module in prop_oneof![
            ".*",
            "weft_agent(::[a-z0-9_:.@]{0,40}){0,3}",
            "weft_agent(::[a-z0-9_]{1,4}){1,3}",
        ],
        release in prop_oneof![".*", "[0-9]{1,6}(\\.[0-9]{1,6}){1,3}(-rc\\.[0-9]{0,6})?"],
    ) {
        if let Some(origin) = Origin::of_server(Program::Agent, &module, &release) {
            prop_assert!(origin.module().chars().all(|c| c.is_ascii_alphanumeric() || "_:".contains(c)));
            prop_assert!(origin.module().split("::").next() == Some("weft_agent"));
            let begins = |part: &str| part.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_');
            prop_assert!(origin.module().split("::").all(begins), "{}", origin.module());
            let numbers = origin.release().replacen("-rc.", ".", 1);
            prop_assert!(origin.release() == UNKNOWN || numbers.chars().all(|c| c.is_ascii_digit() || c == '.'));
        }
    }
}
