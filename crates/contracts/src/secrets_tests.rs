use std::collections::BTreeSet;

use super::*;
use crate::OPERATIONS;
use crate::answers::{ANSWERS, Schemas};

/// Fields an answer has that read like a secret and are none Weft keeps, each with why.
const NO_SECRET: &[(&str, &str)] = &[
    ("AppKeyRotated.key", "what is known of the key, never the key"),
    ("BypassCreated.token", "made by the request itself, and kept as its digest alone"),
    ("BypassList.tokens", "each token's id and scope, never the token"),
    ("DomainRecord.value", "what a DNS record says to everyone"),
    ("KeyRotated.add_key", "the command that puts the public half on a server"),
    ("KeyRotated.public_key", "public"),
    ("SecretKeyView.key", "the key's fingerprint"),
    ("SecretKeyView.values", "how many values are sealed under it"),
    ("ServerConnected.add_key", "the command that puts the public half on a server"),
    ("ServerConnected.public_key", "public"),
    ("ServerView.add_key", "the command that puts the public half on a server"),
    ("ServerView.ssh_key", "the public half"),
    ("TokenCreated.token", "made by the request itself, and kept as its digest alone"),
];

/// Whether a field's name reads like a secret's: one of its words is a word for one.
fn reads_like_a_secret(field: &str) -> bool {
    let words = ["token", "key", "secret", "password", "passphrase", "credential", "value", "script"];
    field.split('_').any(|word| words.contains(&word.trim_end_matches('s')))
}

#[test]
fn every_answer_with_a_field_that_reads_like_a_secret_hands_one_out_or_says_why_not() {
    let mut explained = BTreeSet::new();
    let mut hands_out = BTreeSet::new();
    for answer in ANSWERS {
        let mut schemas = Schemas::new();
        answer.body.schema(&mut schemas);
        for (name, schema) in &schemas {
            let fields = schema["properties"].as_object().into_iter().flatten().map(|(field, _)| field);
            for field in fields.filter(|field| reads_like_a_secret(field)) {
                let field = format!("{name}.{field}");
                if NO_SECRET.iter().any(|(known, _)| *known == field) {
                    explained.insert(field);
                } else {
                    assert!(
                        handed_out_by(answer.id).is_some(),
                        "{} answers {field}: say it hands out a secret (HANDS_OUT), or here why it is none",
                        answer.id
                    );
                    hands_out.insert(answer.id);
                }
            }
        }
    }
    assert_eq!(explained.len(), NO_SECRET.len(), "an exception no answer needs: {explained:?}");
    assert_eq!(hands_out.len(), HANDS_OUT.len(), "an operation that hands out nothing: {hands_out:?}");
}

#[test]
fn every_operation_that_hands_out_a_secret_is_in_the_contract_and_named_by_what_to_run() {
    for out in HANDS_OUT {
        let op = OPERATIONS.iter().find(|op| op.id == out.operation);
        assert!(op.is_some(), "{} is not in the contract", out.operation);
        if let (Some(op), ToASession::Refused { instead }) = (op, out.to_a_session) {
            assert_eq!(format!("weft {}", op.cli.join(" ")), instead);
        }
    }
}
