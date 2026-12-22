use std::collections::BTreeSet;

use super::*;
use crate::OPERATIONS;
use crate::answers::{ANSWERS, Schemas};

/// Fields an answer has that read like a secret and are none Weft keeps, each with why.
const NO_SECRET: &[(&str, &str)] = &[
    ("AppKeyRotated.key", "what is known of the key, never the key"),
    ("BucketKeyHeld.access_key_id", "the key's id, which opens nothing without its secret"),
    ("BypassCreated.token", "made by the request itself, and kept as its digest alone"),
    ("BypassList.tokens", "each token's id and scope, never the token"),
    ("CloudServerDestroyed.bucket_key", "which key the server was handed, by its id"),
    ("DomainRecord.value", "what a DNS record says to everyone"),
    ("HygieneView.ssh_password_auth", "whether the server's SSH takes passwords, never one"),
    ("KeyRotated.add_key", "the command that puts the public half on a server"),
    ("KeyRotated.public_key", "public"),
    ("MarketplaceBackupView.object_key", "where in the team's own bucket the backup is"),
    ("SecretKeyView.key", "the key's fingerprint"),
    ("SecretKeyView.values", "how many values are sealed under it"),
    ("ServerConnected.add_key", "the command that puts the public half on a server"),
    ("ServerConnected.public_key", "public"),
    ("ServerRemoved.bucket_key", "which key the server was handed, by its id"),
    ("ServerView.add_key", "the command that puts the public half on a server"),
    ("ServerView.ssh_key", "the public half"),
    ("StorageView.access_key_id", "the key's id, which opens nothing without its secret"),
    ("TokenCreated.token", "made by the request itself, and kept as its digest alone"),
    ("WebhookCreated.secret", "made by the request itself, and shown this once"),
    ("WebhookSecretRotated.secret", "made by the request itself, and shown this once"),
];

/// Inputs an operation takes that read like a secret and are none, each with why.
const NO_SECRET_INPUT: &[(&str, &str)] = &[
    ("env.copy_from.keys", "the names of variables"),
    ("env.set.key", "a variable's name: `value` is the secret"),
    ("env.unset.key", "a variable's name"),
    ("marketplace.backup_config.access_key", "names a bucket's key: `secret` is what goes with it"),
    ("storage.connect.access_key_id", "names a bucket's key: `secret_access_key` is what goes with it"),
];

/// Whether a field's name reads like a secret's: one of its words is a word for one.
fn reads_like_a_secret(field: &str) -> bool {
    let words = ["token", "key", "secret", "password", "passphrase", "credential", "value", "script"];
    field.split('_').any(|word| words.contains(&word.trim_end_matches('s')))
}

/// The fields `schema` has of its own, with those beside a type flattened into it (`allOf`).
fn fields(schema: &serde_json::Value) -> impl Iterator<Item = &String> {
    let parts = schema["allOf"].as_array().into_iter().flatten().chain([schema]);
    parts.flat_map(|part| part["properties"].as_object().into_iter().flatten().map(|(field, _)| field))
}

#[test]
fn every_answer_with_a_field_that_reads_like_a_secret_hands_one_out_or_says_why_not() {
    let mut explained = BTreeSet::new();
    let mut hands_out = BTreeSet::new();
    let mut unsaid = BTreeSet::new();
    for answer in ANSWERS {
        let mut schemas = Schemas::new();
        answer.body.schema(&mut schemas);
        for (name, schema) in &schemas {
            for field in fields(schema).filter(|field| reads_like_a_secret(field)) {
                let field = format!("{name}.{field}");
                if NO_SECRET.iter().any(|(known, _)| *known == field) {
                    explained.insert(field);
                } else if handed_out_by(answer.id).is_some() {
                    hands_out.insert(answer.id);
                } else {
                    unsaid.insert(format!("{} answers {field}", answer.id));
                }
            }
        }
    }
    assert!(unsaid.is_empty(), "say it hands out a secret (HANDS_OUT), or here why it is none: {unsaid:?}");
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

/// What a person is shown of a call before it is made leaves its secrets out (decision 0238), so an input that is one is
/// said to be.
#[test]
fn every_input_that_reads_like_a_secret_is_said_to_be_one_or_why_not() {
    let mut unsaid = BTreeSet::new();
    let mut explained = BTreeSet::new();
    for op in OPERATIONS {
        for input in op.inputs.iter().filter(|input| reads_like_a_secret(input.name)) {
            let named = format!("{}.{}", op.id, input.name);
            if NO_SECRET_INPUT.iter().any(|(known, _)| *known == named) {
                explained.insert(named);
            } else if !is_secret(op.id, input.name) {
                unsaid.insert(named);
            }
        }
    }
    assert!(unsaid.is_empty(), "say it is one (SECRET_INPUTS), or here why it is none: {unsaid:?}");
    assert_eq!(explained.len(), NO_SECRET_INPUT.len(), "an exception no input needs: {explained:?}");
    for (id, name) in SECRET_INPUTS {
        let op = OPERATIONS.iter().find(|op| op.id == *id);
        assert!(
            op.is_some_and(|op| op.inputs.iter().any(|input| input.name == *name)),
            "{id} takes no {name}"
        );
    }
}
