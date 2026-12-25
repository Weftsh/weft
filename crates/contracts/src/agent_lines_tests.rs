//! What an agent and a control plane a release apart make of each other's word on Weft's own lines.

use serde_json::{Value, json};

use super::*;
use crate::Claimed;

/// The answers of before the field, as they were written then.
const BEFORE: [&str; 4] = [
    "{}",
    r#"{"changed":true}"#,
    r#"{"update":{"action":"go_back"}}"#,
    r#"{"job":{"id":"job_1","work":{"kind":"run","project":"prj_1","revision":"rev_1","command":"date"},"lease_seconds":60}}"#,
];

#[test]
fn an_answer_of_before_the_field_says_to_send_nothing_and_is_written_as_it_was() {
    for before in BEFORE {
        let claimed: Claimed = serde_json::from_str(before).unwrap();
        assert_eq!(claimed.lines_from, None);
        assert_eq!(serde_json::to_string(&claimed).unwrap(), before, "byte for byte");
    }
}

#[test]
fn each_level_a_server_may_be_asked_for_has_its_word_and_no_other_level_has_one() {
    let words =
        Level::ALL.map(|level| LinesFrom::level(level).map(|from| serde_json::to_value(from).unwrap()));
    assert_eq!(words, [Some(json!("error")), Some(json!("warn")), Some(json!("info")), None, None]);
}

/// Read as an agent that has never heard of the field reads it, which a name none knows stands for here; and with a
/// level of a later release.
#[test]
fn an_agent_takes_its_job_past_a_field_or_a_level_it_does_not_know() {
    let job = BEFORE[3];
    let before: Claimed = serde_json::from_str(job).unwrap();
    let with = |field: &str, said: &str| {
        let mut answer: Value = serde_json::from_str(job).unwrap();
        answer[field] = json!(said);
        serde_json::from_value::<Claimed>(answer).unwrap()
    };
    assert_eq!(with("lines_from_of_a_later_release", "warn"), before);
    assert_eq!(with("lines_from", "warn"), Claimed { lines_from: Some(LinesFrom::Warn), ..before.clone() });
    assert_eq!(with("lines_from", "notice"), Claimed { lines_from: Some(LinesFrom::Unknown), ..before });
}
