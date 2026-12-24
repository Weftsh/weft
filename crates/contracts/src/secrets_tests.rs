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

/// What the contract says a session is given and refused, by operation: `HANDS_OUT` and `NO_SESSION` together.
fn said_by_the_contract() -> BTreeMap<&'static str, ToASession> {
    let handed_out = HANDS_OUT.iter().map(|out| (out.operation, out.to_a_session));
    let refused = NO_SESSION.iter().map(|no| (no.operation, ToASession::Refused { instead: no.instead }));
    handed_out.chain(refused).collect()
}

/// Where `decision` says something else than `contract` of what a session is given: a sentence for each operation, with
/// the line that puts it right. Of an operation's lines the last counts, for a later "Changed" section corrects an
/// earlier one.
fn said_otherwise(contract: &BTreeMap<&str, ToASession>, decision: &str) -> Vec<String> {
    let mut decided = BTreeMap::new();
    for (operation, said) in decision.lines().filter_map(|line| line.strip_prefix("- `")?.split_once("` is "))
    {
        if let Some(word) = ["given", "refused"].into_iter().find(|word| said.starts_with(word)) {
            decided.insert(operation, word);
        }
    }
    let unlisted = decided.iter().filter(|(id, word)| **word == "refused" && !contract.contains_key(*id));
    let operations: BTreeSet<&str> = contract.keys().chain(unlisted.map(|(id, _)| id)).copied().collect();
    let mut wrong = Vec::new();
    for id in operations {
        let (contract_says, word, rest) = match contract.get(id) {
            Some(ToASession::Refused { instead }) => {
                ("is refused", "refused", format!(" to a session (`403`), and says to run `{instead}`."))
            }
            Some(ToASession::Given(why)) => ("is given", "given", format!(": {why}.")),
            None => ("is given (on neither list)", "given", " to a session: <why>.".to_owned()),
        };
        let decision_says = match decided.get(id) {
            Some(said) if *said == word => continue,
            Some(said) => format!("says it is {said}"),
            None => "says nothing of it".to_owned(),
        };
        wrong.push(format!(
            "`{id}` {contract_says} in the contract, and the decision {decision_says}: write \
             \"- `{id}` is {word}{rest}\" there, in a new section \"## Changed <day>: <what changed>\""
        ));
    }
    wrong
}

#[test]
fn decision_0042_says_what_a_session_is_given_and_refused_as_the_contract_does() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../docs/decisions/0042-the-dashboard.md");
    let decision = std::fs::read_to_string(path).unwrap();
    let wrong = said_otherwise(&said_by_the_contract(), &decision);
    assert!(wrong.is_empty(), "docs/decisions/0042-the-dashboard.md:\n{}", wrong.join("\n"));
}

/// Decision 0042's own lines as #336 and #370 found them (`25760446`, `a099fdf5`), and the ones that put them right
/// (`92733fec`, `c67ae201`).
#[test]
fn a_decision_left_as_it_was_is_told_which_line_to_write() {
    const BEFORE: &str = "\
- `env.pull` is refused to a session (`403`), which says to run `weft env pull`. A person's own token, the operator's
  and an agent's in its scope read them as before.
- `servers.install_script` is given: the Servers page shows it to copy, and the key it holds enrols that one server.
- `env.export` is given: its key opens only the file mailed to an address the team confirmed (decision 0200).
";
    const TOKENS_AND_RUNS: &str = "\
- `tokens.create` is refused to a session (`403`), for every reach, and says to run `weft tokens create`.
- `runs.create` is refused to a session (`403`), with or without a deployment, and says to run `weft run`.
- A request refused so takes no part in idempotency keys (decision 0031): a member's keys are shared by their token and
";
    const INSTALL_SCRIPT: &str = "\
- `servers.install_script` is refused to a session (`403`), before the server is installed and after, and says to run
";
    let mut contract = BTreeMap::from([
        ("env.pull", ToASession::Refused { instead: "weft env pull" }),
        ("env.export", ToASession::Given("the key opens only the file")),
        ("servers.install_script", ToASession::Given("the Servers page shows it")),
        ("tokens.create", ToASession::Refused { instead: "weft tokens create" }),
        ("runs.create", ToASession::Refused { instead: "weft run" }),
    ]);
    let write = "there, in a new section \"## Changed <day>: <what changed>\"";
    assert_eq!(
        said_otherwise(&contract, BEFORE),
        [
            format!(
                "`runs.create` is refused in the contract, and the decision says nothing of it: write \"- `runs.create` \
                 is refused to a session (`403`), and says to run `weft run`.\" {write}"
            ),
            format!(
                "`tokens.create` is refused in the contract, and the decision says nothing of it: write \"- \
                 `tokens.create` is refused to a session (`403`), and says to run `weft tokens create`.\" {write}"
            ),
        ]
    );
    let decision = format!("{BEFORE}{TOKENS_AND_RUNS}");
    assert_eq!(said_otherwise(&contract, &decision), [""; 0]);

    contract.insert("servers.install_script", ToASession::Refused { instead: "weft servers install-script" });
    assert_eq!(
        said_otherwise(&contract, &decision),
        [format!(
            "`servers.install_script` is refused in the contract, and the decision says it is given: write \"- \
             `servers.install_script` is refused to a session (`403`), and says to run `weft servers \
             install-script`.\" {write}"
        )]
    );
    let decision = format!("{decision}{INSTALL_SCRIPT}");
    assert_eq!(said_otherwise(&contract, &decision), [""; 0], "the last line counts");

    // The other way round: a refusal the contract dropped, or gives.
    contract.remove("runs.create");
    contract.insert("env.pull", ToASession::Given("nothing in it is secret"));
    assert_eq!(
        said_otherwise(&contract, &decision),
        [
            format!(
                "`env.pull` is given in the contract, and the decision says it is refused: write \"- `env.pull` is \
                 given: nothing in it is secret.\" {write}"
            ),
            format!(
                "`runs.create` is given (on neither list) in the contract, and the decision says it is refused: \
                 write \"- `runs.create` is given to a session: <why>.\" {write}"
            ),
        ]
    );
}
