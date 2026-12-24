use std::collections::{BTreeMap, BTreeSet};

use super::*;
use crate::OPERATIONS;
use crate::answers::{ANSWERS, Schemas};
use crate::effect::Does;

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
    ("ServerInstalled.keeps_ssh_key", "whether Weft keeps its key, true or false"),
    ("ServerView.keeps_ssh_key", "whether the team wants Weft's key kept, true or false"),
    ("ServerView.ssh_key", "the public half"),
    ("StorageView.access_key_id", "the key's id, which opens nothing without its secret"),
    ("TokenCreated.token", "made by the request itself, and kept as its digest alone"),
    ("WebhookCreated.secret", "made by the request itself, and shown this once"),
    ("WebhookSecretRotated.secret", "made by the request itself, and shown this once"),
];

/// Fields an answer has that read like a token and let nobody act on the API, each with why.
const OPENS_NO_API: &[(&str, &str)] = &[
    ("BypassCreated.token", "opens a project's protected previews, never the API"),
    ("BypassList.tokens", "each token's id and scope, never the token"),
];

/// Inputs an operation takes that read like a secret and are none, each with why.
const NO_SECRET_INPUT: &[(&str, &str)] = &[
    ("env.copy_from.keys", "the names of variables"),
    ("env.set.key", "a variable's name: `value` is the secret"),
    ("env.unset.key", "a variable's name"),
    ("marketplace.backup_config.access_key", "names a bucket's key: `secret` is what goes with it"),
    ("servers.connect.keep_key", "whether Weft keeps its key, true or false"),
    ("servers.install.keep_key", "whether Weft keeps its key, true or false"),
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

/// The answers with a token that acts on the API, of the operations `refused` does not refuse a session, and the
/// exceptions of `OPENS_NO_API` met on the way.
fn a_session_would_be_answered(refused: impl Fn(&str) -> bool) -> (BTreeSet<String>, BTreeSet<String>) {
    let (mut answered, mut excepted) = (BTreeSet::new(), BTreeSet::new());
    for answer in ANSWERS {
        let mut schemas = Schemas::new();
        answer.body.schema(&mut schemas);
        for (name, schema) in &schemas {
            for field in fields(schema)
                .filter(|field| field.split('_').any(|word| word.trim_end_matches('s') == "token"))
            {
                let field = format!("{name}.{field}");
                if OPENS_NO_API.iter().any(|(known, _)| *known == field) {
                    excepted.insert(field);
                } else if !refused(answer.id) {
                    answered.insert(format!("{} answers {field}", answer.id));
                }
            }
        }
    }
    (answered, excepted)
}

/// A session handed a token would go on after its browser is signed out, so whatever answers one is refused to it.
#[test]
fn no_operation_a_session_may_ask_for_answers_a_token_that_acts_on_the_api() {
    let (answered, excepted) = a_session_would_be_answered(|id| refused_to_a_session(id).is_some());
    assert!(answered.is_empty(), "refuse it to a session, or say why it opens no API: {answered:?}");
    assert_eq!(excepted.len(), OPENS_NO_API.len(), "an exception no answer needs: {excepted:?}");
    // As it was while a session could make a token.
    let (answered, _) = a_session_would_be_answered(|id| id == "env.pull");
    assert_eq!(answered, BTreeSet::from(["tokens.create answers TokenCreated.token".to_owned()]));
}

#[test]
fn says_what_a_session_is_refused_in_words_that_fit() {
    let said = |id| refused_to_a_session(id).unwrap_or_default();
    assert_eq!(
        said("env.pull"),
        "a browser's session is not given a project's variables: run `weft env pull`"
    );
    assert_eq!(said("tokens.create"), "a browser's session may not make a token: run `weft tokens create`");
    assert_eq!(said("runs.create"), "a browser's session may not run a command: run `weft run`");
    assert_eq!(said("members.add"), "a browser's session may not add a member: run `weft members add`");
    assert_eq!(refused_to_a_session("tokens.list"), None);
}

#[test]
fn every_operation_no_session_may_ask_for_is_a_change_in_the_contract_named_by_what_to_run() {
    for refused in NO_SESSION {
        let op = OPERATIONS.iter().find(|op| op.id == refused.operation);
        assert!(op.is_some_and(|op| op.effect.does != Does::HandsOut), "{} is no change", refused.operation);
        assert_eq!(op.map(|op| format!("weft {}", op.cli.join(" "))), Some(refused.instead.to_owned()));
    }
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

const DECISION: &str = "docs/decisions/0042-the-dashboard.md";

fn decision_0042() -> String {
    std::fs::read_to_string(format!("{}/../../{DECISION}", env!("CARGO_MANIFEST_DIR"))).unwrap()
}

/// What decision 0042 says of each operation it has a line on, `true` for refused: a line starts with
/// "- `<operation>` is given" or "- `<operation>` is refused", and the last one counts, as a later "Changed" section
/// corrects the earlier ones.
fn said_by(decision: &str) -> BTreeMap<&str, bool> {
    let lines = decision.lines().filter_map(|line| line.strip_prefix("- `")?.split_once("` is "));
    lines
        .filter_map(|(operation, said)| match said {
            said if said.starts_with("refused") => Some((operation, true)),
            said if said.starts_with("given") => Some((operation, false)),
            _ => None,
        })
        .collect()
}

/// The line decision 0042 needs on `operation` to say what the contract says.
fn line_on(operation: &str) -> String {
    let instead = NO_SESSION.iter().find(|no| no.operation == operation).map(|no| no.instead);
    match (instead, handed_out_by(operation).map(|out| out.to_a_session)) {
        (Some(instead), _) | (None, Some(ToASession::Refused { instead })) => {
            format!("- `{operation}` is refused to a session (`403`), and says to run `{instead}`.")
        }
        (None, Some(ToASession::Given(why))) => format!("- `{operation}` is given to a session: {why}."),
        (None, None) => format!("- `{operation}` is given to a session: <why it may be>."),
    }
}

/// Where `decision` says something else than the contract of what a browser's session is refused, by operation, each with
/// the line to write.
fn at_odds(decision: &str) -> BTreeMap<&str, String> {
    let said = said_by(decision);
    let listed = HANDS_OUT.iter().map(|out| out.operation).chain(NO_SESSION.iter().map(|no| no.operation));
    let refused_there = said.iter().filter(|(_, refused)| **refused).map(|(operation, _)| *operation);
    let in_words = |refused: bool| if refused { "is refused" } else { "is given" };
    listed
        .chain(refused_there)
        .filter_map(|operation| {
            let refused = refused_to_a_session(operation).is_some();
            let there = said.get(operation).copied();
            (there != Some(refused)).then(|| {
                let message = format!(
                    "`{operation}` {} by the contract (weft_contracts::secrets), and {DECISION} says {}. Write there, \
                     in a section \"## Changed <day> <month> <year>: <what changed>\" at the end:\n{}",
                    in_words(refused),
                    there.map_or("nothing of it".to_owned(), |there| format!("it {}", in_words(there))),
                    line_on(operation)
                );
                (operation, message)
            })
        })
        .collect()
}

/// #336 and #370 changed what a session is refused and left the decision as it was: somebody could later put the old way
/// back "per the decision".
#[test]
fn decision_0042_says_what_the_contract_says_a_session_is_refused() {
    let decision = decision_0042();
    let at_odds: Vec<String> = at_odds(&decision).into_values().collect();
    assert!(at_odds.is_empty(), "{}", at_odds.join("\n\n"));
}

/// `decision` is at odds with the contract on `operations` alone, and on none once each has the line its message gives.
fn is_put_right_by_the_lines_it_is_told(decision: &str, operations: &[&str]) {
    let found = at_odds(decision);
    assert_eq!(found.keys().copied().collect::<Vec<_>>(), operations);
    let lines: Vec<&str> = found.values().filter_map(|message| message.lines().last()).collect();
    let corrected = format!("{decision}\n## Changed 1 January 2027: put right\n\n{}\n", lines.join("\n"));
    assert_eq!(at_odds(&corrected), BTreeMap::new());
}

/// As #336 left it.
#[test]
fn a_decision_silent_on_what_a_session_is_refused_is_at_odds() {
    let decision = decision_0042();
    let silent_on =
        |line: &&str| ["- `tokens.create` is", "- `runs.create` is"].iter().any(|on| line.starts_with(on));
    let silent = decision.lines().filter(|line| !silent_on(line)).collect::<Vec<_>>().join("\n");
    is_put_right_by_the_lines_it_is_told(&silent, &["runs.create", "tokens.create"]);
    assert_eq!(
        at_odds(&silent)["tokens.create"],
        "`tokens.create` is refused by the contract (weft_contracts::secrets), and docs/decisions/0042-the-dashboard.md \
         says nothing of it. Write there, in a section \"## Changed <day> <month> <year>: <what changed>\" at the end:\n\
         - `tokens.create` is refused to a session (`403`), and says to run `weft tokens create`."
    );
}

/// As #370 left it, and the other way round.
#[test]
fn a_decision_whose_last_word_is_the_other_one_is_at_odds() {
    let decision = decision_0042();
    let given =
        decision.replace("- `servers.install_script` is refused", "- `servers.install_script` is given");
    is_put_right_by_the_lines_it_is_told(&given, &["servers.install_script"]);
    assert!(at_odds(&given)["servers.install_script"].contains("0042-the-dashboard.md says it is given."));

    let refused = format!("{decision}\n- `env.export` is refused to a session (`403`).\n");
    is_put_right_by_the_lines_it_is_told(&refused, &["env.export"]);
}

#[test]
fn a_decision_that_refuses_what_the_contract_lists_nowhere_is_at_odds() {
    let refused = format!("{}\n- `tokens.list` is refused to a session (`403`).\n", decision_0042());
    is_put_right_by_the_lines_it_is_told(&refused, &["tokens.list"]);
    assert!(at_odds(&refused)["tokens.list"].starts_with("`tokens.list` is given by the contract"));
}
