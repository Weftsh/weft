//! The router's freeze and wake table must equal the TLA+ model's, entry for entry.

use std::collections::BTreeSet;

use crate::wake::{AppMode, MODE_TRANSITIONS};

const SPEC: &str = include_str!("../../../specs/tla/FreezeWake.tla");

fn between<'a>(text: &'a str, start: &str, end: &str) -> &'a str {
    let from = text.find(start).expect("start marker") + start.len();
    let to = text[from..].find(end).expect("end marker") + from;
    &text[from..to]
}

fn unquote(item: &str) -> String {
    item.trim().trim_matches('"').to_owned()
}

#[test]
fn the_rust_table_equals_the_tla_model() {
    let spec: BTreeSet<(String, String, String)> =
        between(SPEC, "\\* BEGIN TRANSITIONS", "\\* END TRANSITIONS")
            .split("<<")
            .skip(1)
            .map(|chunk| {
                let parts: Vec<String> = chunk.split(">>").next().unwrap().split(',').map(unquote).collect();
                assert_eq!(parts.len(), 3, "a transition is <<from, event, to>>: {chunk}");
                (parts[0].clone(), parts[1].clone(), parts[2].clone())
            })
            .collect();
    let code: BTreeSet<(String, String, String)> = MODE_TRANSITIONS
        .iter()
        .map(|(from, event, to)| {
            (from.as_str().to_owned(), event.as_str().to_owned(), to.as_str().to_owned())
        })
        .collect();
    assert_eq!(code.len(), MODE_TRANSITIONS.len(), "the Rust table repeats an entry");
    assert_eq!(code, spec, "wake.rs and FreezeWake.tla disagree");
}

#[test]
fn the_rust_modes_equal_the_tla_model() {
    let spec: BTreeSet<String> = between(SPEC, "Modes == {", "}").split(',').map(unquote).collect();
    let code: BTreeSet<String> = AppMode::ALL.iter().map(|m| m.as_str().to_owned()).collect();
    assert_eq!(code, spec);
}
