//! The Rust transition table must equal the TLA+ model's, entry for entry.

use std::collections::BTreeSet;

use crate::lifecycle::{AppState, TRANSITIONS};

const SPEC: &str = include_str!("../../../specs/tla/Lifecycle.tla");

fn between<'a>(text: &'a str, start: &str, end: &str) -> &'a str {
    let from = text.find(start).expect("start marker") + start.len();
    let to = text[from..].find(end).expect("end marker") + from;
    &text[from..to]
}

fn unquote(item: &str) -> String {
    item.trim().trim_matches('"').to_owned()
}

fn spec_transitions() -> BTreeSet<(String, String, String)> {
    between(SPEC, "\\* BEGIN TRANSITIONS", "\\* END TRANSITIONS")
        .split("<<")
        .skip(1)
        .map(|chunk| {
            let parts: Vec<String> = chunk
                .split(">>")
                .next()
                .unwrap()
                .split(',')
                .map(unquote)
                .collect();
            assert_eq!(parts.len(), 3, "a transition is <<from, event, to>>: {chunk}");
            (parts[0].clone(), parts[1].clone(), parts[2].clone())
        })
        .collect()
}

#[test]
fn the_rust_table_equals_the_tla_model() {
    let code: BTreeSet<(String, String, String)> = TRANSITIONS
        .iter()
        .map(|(from, event, to)| {
            (
                from.as_str().to_owned(),
                event.as_str().to_owned(),
                to.as_str().to_owned(),
            )
        })
        .collect();
    let spec = spec_transitions();
    assert_eq!(code.len(), TRANSITIONS.len(), "the Rust table repeats an entry");
    let only_code: Vec<_> = code.difference(&spec).collect();
    let only_spec: Vec<_> = spec.difference(&code).collect();
    assert!(
        only_code.is_empty() && only_spec.is_empty(),
        "lifecycle.rs and Lifecycle.tla disagree.\nOnly in Rust: {only_code:?}\nOnly in TLA+: {only_spec:?}"
    );
}

#[test]
fn the_rust_states_equal_the_tla_model() {
    let spec: BTreeSet<String> = between(SPEC, "States == {", "}")
        .split(',')
        .map(unquote)
        .collect();
    let code: BTreeSet<String> = AppState::ALL.iter().map(|s| s.as_str().to_owned()).collect();
    assert_eq!(code, spec);
}
