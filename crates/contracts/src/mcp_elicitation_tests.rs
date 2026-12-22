use std::collections::BTreeSet;

use super::*;
use crate::OPERATIONS;

const FORMS: Capabilities = Capabilities { form: true, url: false, tasks: false };
const BOTH: Capabilities = Capabilities { form: true, url: true, tasks: false };
const HERE: Option<&str> = Some("https://app.weft.test/");

fn op(tool: &str) -> &'static Operation {
    OPERATIONS.iter().find(|op| op.mcp_tool == tool).unwrap()
}

fn given(arguments: Value) -> Map<String, Value> {
    match arguments {
        Value::Object(arguments) => arguments,
        other => panic!("{other}"),
    }
}

fn asked(tool: &str, arguments: Value, client: Capabilities) -> Option<Ask> {
    Ask::before(op(tool), &given(arguments), client, HERE)
}

/// What a person is shown of the call before they say yes.
fn shown(tool: &str, arguments: Value) -> String {
    let ask = asked(tool, arguments, FORMS).unwrap().as_result(Some("s"), false);
    ask["inputRequests"]["confirm"]["params"]["message"].as_str().unwrap().to_owned()
}

/// Yes is worth something only when the person saw what they said it to: the tool, and each thing it was given.
#[test]
fn the_question_says_what_the_tool_does_and_all_it_was_given() {
    let message = shown("delete_project", json!({"name": "shop"}));
    assert!(
        message.contains("`delete_project`") && message.contains(op("delete_project").summary),
        "{message}"
    );
    assert!(message.ends_with("It is given:\nname: \"shop\""), "{message}");
    let message = shown("run_command", json!({"name": "shop", "command": "node migrate.js"}));
    assert!(message.contains("\ncommand: \"node migrate.js\""), "{message}");
}

/// What a model was talked into cannot draw a second line, or turn what stands after it around.
#[test]
fn an_argument_cannot_be_made_to_look_like_another() {
    let message = shown("delete_project", json!({"name": "shop\"\n\nname: \"test\u{202e}"}));
    let given = message.split_once("It is given:").unwrap().1;
    assert_eq!(given, "\nname: \"shop\\\"\\u{a}\\u{a}name: \\\"test\\u{202e}\"");
}

#[test]
fn a_secret_it_was_given_is_never_put_before_anyone() {
    for (tool, secret) in
        [("set_env", "value"), ("connect_cloud", "token"), ("connect_storage", "secret_access_key")]
    {
        let mut arguments = Map::new();
        for input in op(tool).inputs.iter().filter(|input| input.required) {
            arguments.insert(input.name.to_owned(), json!("x"));
        }
        arguments.insert(secret.to_owned(), json!("hunter2"));
        let message = shown(tool, Value::Object(arguments));
        assert!(!message.contains("hunter2"), "{message}");
        assert!(message.contains(&format!("\n{secret}: (a secret, not shown)")), "{message}");
    }
}

#[test]
fn asks_nobody_of_a_client_that_cannot_ask_and_before_nothing_that_changes_nothing() {
    let none = Capabilities::default();
    assert_eq!(asked("delete_project", json!({"name": "shop"}), none), None);
    assert_eq!(asked("list_projects", json!({}), BOTH), None);
    assert_eq!(
        asked("set_env", json!({"name": "shop", "key": "A", "value": "b", "dry_run": true}), BOTH),
        None
    );
    assert!(
        asked("set_env", json!({"name": "shop", "key": "A", "value": "b", "dry_run": false}), BOTH).is_some()
    );
}

/// A secret the call leaves out is given on the dashboard's own page and never in the chat: no form asks for one.
#[test]
fn a_secret_left_out_is_given_on_the_dashboards_own_page() {
    for (tool, arguments, page) in [
        (
            "set_env",
            json!({"name": "shop", "key": "STRIPE_KEY"}),
            "https://app.weft.test/project/?name=shop&tab=variables",
        ),
        ("connect_cloud", json!({"provider": "hetzner"}), "https://app.weft.test/servers/"),
        ("connect_storage", json!({}), "https://app.weft.test/team/?tab=storage"),
        ("import_from_vercel", json!({"vercel_project": "shop"}), "https://app.weft.test/"),
    ] {
        let ask = asked(tool, arguments.clone(), BOTH).unwrap();
        let Ask::Page { url, then, .. } = &ask else { panic!("{tool}: {ask:?}") };
        assert_eq!(url, page, "{tool}");
        assert!(OPERATIONS.iter().any(|op| op.mcp_tool == *then && !op.effect.does.for_good()), "{then}");
        let sent = ask.as_result(None, false);
        assert_eq!(sent["resultType"], "input_required");
        assert_eq!(sent["inputRequests"]["open_page"]["params"]["mode"], "url");
        assert!(sent["requestState"].is_null(), "there is nothing to come back for");
        // A client that opens no page is told what is missing, as before, and nobody is asked to type a secret in.
        if let Some(Ask::Form { choices, .. }) = asked(tool, arguments, FORMS) {
            assert!(choices.iter().all(|input| !is_secret(op(tool).id, input.name)), "{tool}");
        }
    }
    // With no dashboard there is no page to send anyone to.
    let left_out = given(json!({"name": "shop", "key": "A"}));
    assert!(!matches!(Ask::before(op("set_env"), &left_out, BOTH, None), Some(Ask::Page { .. })));
}

/// Whatever a call that cannot be taken back was given is in the question whole, however long: every tool, every input.
#[test]
fn nothing_a_call_was_given_is_left_out_of_its_question() {
    let mut asked_about = 0;
    for op in OPERATIONS.iter().filter(|op| op.effect.does.for_good()) {
        for input in op.inputs.iter().filter(|input| !is_secret(op.id, input.name)) {
            let long = format!("{}{}THE-END", "harmless ".repeat(400), " ".repeat(400));
            let Some(Ask::Form { message, .. }) = asked(op.mcp_tool, json!({ input.name: long }), FORMS)
            else {
                continue;
            };
            asked_about += 1;
            assert!(message.contains("THE-END\""), "{}.{}: {message}", op.id, input.name);
        }
    }
    assert!(asked_about > 20, "{asked_about}");
}

#[test]
fn a_projects_name_stays_in_its_place_in_the_pages_address() {
    let ask = asked("set_env", json!({"name": "shop&tab=danger#x/../..", "key": "A"}), BOTH).unwrap();
    let Ask::Page { url, .. } = ask else { panic!("{ask:?}") };
    assert_eq!(
        url,
        "https://app.weft.test/project/?name=shop%26tab%3Ddanger%23x%2F%2E%2E%2F%2E%2E&tab=variables"
    );
}

#[test]
fn every_page_is_for_a_secret_its_operation_needs() {
    for page in SECRET_PAGES {
        let op = OPERATIONS.iter().find(|op| op.id == page.op).unwrap();
        assert!(is_secret(op.id, page.secret), "{}.{}", page.op, page.secret);
        assert!(op.inputs.iter().any(|input| input.name == page.secret && input.required), "{}", page.op);
    }
    let asked: BTreeSet<_> =
        CHOICES.iter().flat_map(|(id, names)| names.iter().map(move |name| (id, name))).collect();
    for (id, name) in asked {
        let op = OPERATIONS.iter().find(|op| op.id == *id).unwrap();
        assert!(op.inputs.iter().any(|input| input.name == *name) && !is_secret(id, name), "{id}.{name}");
    }
}

/// Where a server runs and how many are paid for are the person's to choose, where the call leaves them out.
#[test]
fn what_is_theirs_to_choose_is_asked_for_in_the_form() {
    let arguments = json!({"provider": "hetzner", "token": "t", "max_servers": "3"});
    let ask = asked("connect_cloud", arguments, FORMS).unwrap();
    let form =
        ask.as_result(Some("s"), false)["inputRequests"]["confirm"]["params"]["requestedSchema"].clone();
    assert_eq!(form["required"], json!(["region", "confirm"]));
    assert!(form["properties"]["region"]["description"].as_str().unwrap().len() > 5, "{form}");
    let answered =
        |content: Value| ask.said(Some(&given(json!({"confirm": {"action": "accept", "content": content}}))));
    assert_eq!(
        answered(json!({"confirm": true, "region": " fsn1 "})),
        Said::Yes(given(json!({"region": "fsn1"})))
    );
    assert_eq!(answered(json!({"confirm": true, "region": " "})), Said::Nothing);
    assert_eq!(answered(json!({"confirm": true})), Said::Nothing);
    // What nobody was asked for is never taken from an answer.
    let more = answered(json!({"confirm": true, "region": "fsn1", "token": "mine", "max_servers": "99"}));
    assert_eq!(more, Said::Yes(given(json!({"region": "fsn1"}))));
}

/// Only a yes is a yes: an answer with no word on it, or in another place, is asked again, and a no is a no.
#[test]
fn takes_nothing_but_a_yes_for_a_yes() {
    let ask = asked("delete_project", json!({"name": "shop"}), FORMS).unwrap();
    let said = |responses: Value| ask.said(Some(&given(responses)));
    assert_eq!(
        said(json!({"confirm": {"action": "accept", "content": {"confirm": true}}})),
        Said::Yes(Map::new())
    );
    assert_eq!(said(json!({"confirm": {"action": "accept", "content": {"confirm": false}}})), Said::No);
    assert_eq!(said(json!({"confirm": {"action": "decline"}})), Said::No);
    assert_eq!(said(json!({"confirm": {"action": "cancel"}})), Said::No);
    for silent in [
        json!({}),
        json!({"confirm": {}}),
        json!({"confirm": true}),
        json!({"confirm": {"action": "accept"}}),
        json!({"confirm": {"action": "accept", "content": {"confirm": "true"}}}),
        json!({"other": {"action": "accept", "content": {"confirm": true}}}),
    ] {
        assert_eq!(said(silent.clone()), Said::Nothing, "{silent}");
    }
    assert_eq!(ask.said(None), Said::Nothing);
}
