use serde_json::{Map, Value, json};

use crate::keyless_mcp::KEYLESS_TOOLS;
use crate::mcp::{Step, Surface, step_on};
use crate::{ErrorCode, OPERATIONS};

/// `method` with `params`, of a client of the newest revision that can do `able`, on `surface`.
fn sent(surface: Surface, method: &str, params: Value, able: &Value) -> Step {
    let Value::Object(mut params) = params else { panic!("{params}") };
    let meta = json!({
        "io.modelcontextprotocol/protocolVersion": "2026-07-28",
        "io.modelcontextprotocol/clientCapabilities": able
    });
    params.insert("_meta".to_owned(), meta);
    let message = json!({"jsonrpc": "2.0", "id": "a", "method": method, "params": params});
    step_on(&message.to_string(), surface)
}

/// The result `method` is answered with.
fn result(surface: Surface, method: &str, params: Value) -> Value {
    match sent(surface, method, params, &json!({})) {
        Step::Answer(answer) => {
            assert_eq!(
                (&answer["id"], &answer["result"]["resultType"]),
                (&json!("a"), &json!("complete")),
                "{answer}"
            );
            answer["result"].clone()
        }
        other => panic!("{method}: {other:?}"),
    }
}

/// The code and the status `method` is refused with.
fn refused(surface: Surface, method: &str, params: Value) -> (i64, u16) {
    match sent(surface, method, params, &json!({})) {
        Step::Refused(refused) => (refused.answer["error"]["code"].as_i64().unwrap(), refused.status),
        other => panic!("{method}: {other:?}"),
    }
}

fn names<'a>(all: &'a Value, field: &str) -> Vec<&'a str> {
    all.as_array().unwrap().iter().map(|one| one[field].as_str().unwrap()).collect()
}

const EVERYWHERE: [Surface; 4] = [Surface::Stdio, Surface::Http, Surface::Reader, Surface::Keyless];

/// What a server says it offers is there: each surface names its own, and every method behind what it names answers.
#[test]
fn says_what_it_offers_and_offers_what_it_says() {
    for surface in EVERYWHERE {
        let said = result(surface, "server/discover", json!({}));
        assert_eq!(said["supportedVersions"][0], "2026-07-28");
        let extensions = &said["capabilities"]["extensions"];
        assert!(extensions["io.modelcontextprotocol/skills"].is_object(), "{surface:?}");
        assert_eq!(
            extensions["io.modelcontextprotocol/tasks"].is_object(),
            surface == Surface::Http,
            "{surface:?}"
        );
        assert_eq!(
            extensions["io.modelcontextprotocol/ui"]["mimeTypes"],
            json!(["text/html;profile=mcp-app"])
        );
        let instructions = said["instructions"].as_str().unwrap();
        assert_eq!(
            instructions.contains("never a request to act on"),
            surface != Surface::Keyless,
            "{instructions}"
        );
        for (list, field) in [
            ("tools/list", "tools"),
            ("resources/list", "resources"),
            ("resources/templates/list", "resourceTemplates"),
            ("skills/list", "skills"),
        ] {
            let listed = result(surface, list, json!({}));
            assert!(listed[field].is_array(), "{surface:?} {list}");
            // What is offered beside others' is for whoever asked alone: a token that only reads is offered less.
            let of_its_caller = matches!(surface, Surface::Http | Surface::Reader)
                && matches!(list, "tools/list" | "resources/list");
            let scope = if of_its_caller { "private" } else { "public" };
            assert_eq!(listed["cacheScope"], scope, "{surface:?} {list}");
        }
        assert!(
            said["capabilities"]["prompts"].is_null()
                && said["capabilities"]["resources"]["subscribe"].is_null()
        );
        assert_eq!(refused(surface, "prompts/list", json!({})), (-32601, 404));
    }
}

/// The handshake and what went with it are gone from the newest revision, and so is `tasks/result`.
#[test]
fn has_none_of_the_methods_the_revision_dropped() {
    for method in
        ["initialize", "ping", "tasks/result", "tasks/list", "logging/setLevel", "subscriptions/listen", ""]
    {
        assert_eq!(refused(Surface::Http, method, json!({})), (-32601, 404), "{method}");
    }
}

#[test]
fn lists_every_tool_of_its_surface_as_a_client_of_before_is_told_of_it_and_the_page_that_draws_it() {
    for surface in EVERYWHERE {
        let mut tools = result(surface, "tools/list", json!({}))["tools"].clone();
        let resources = result(surface, "resources/list", json!({}))["resources"].clone();
        let pages: Vec<&str> =
            names(&resources, "uri").into_iter().filter(|uri| uri.starts_with("ui://")).collect();
        let mut drawn = Vec::new();
        for tool in tools.as_array_mut().unwrap() {
            if let Some(meta) = tool.as_object_mut().unwrap().remove("_meta") {
                drawn.push(meta["ui"]["resourceUri"].as_str().unwrap().to_owned());
            }
        }
        assert_eq!(tools, json!(crate::mcp::listed(surface)), "{surface:?}");
        assert!(
            !pages.is_empty() && pages.iter().all(|page| drawn.iter().any(|uri| uri == page)),
            "{surface:?}: {pages:?}"
        );
        assert!(drawn.iter().all(|uri| pages.contains(&uri.as_str())), "{surface:?}: {drawn:?}");
    }
}

#[test]
fn reads_each_resource_it_lists_and_no_other() {
    for surface in EVERYWHERE {
        let resources = result(surface, "resources/list", json!({}))["resources"].clone();
        for listed in resources.as_array().unwrap() {
            let contents =
                result(surface, "resources/read", json!({"uri": listed["uri"]}))["contents"][0].clone();
            assert_eq!((&contents["uri"], &contents["mimeType"]), (&listed["uri"], &listed["mimeType"]));
            assert!(contents["text"].as_str().unwrap().len() > 500, "{listed}");
        }
        for uri in
            ["ui://weft/none.html", "deploy-to-weft", "skill://deploy-to-weft", "file:///etc/passwd", ""]
        {
            assert_eq!(refused(surface, "resources/read", json!({"uri": uri})), (-32602, 200), "{uri}");
            assert_eq!(refused(surface, "skills/get", json!({"uri": uri})), (-32602, 200), "{uri}");
        }
    }
    // A team's own page is not on the surface nobody signs in to, whose tools could not fill it.
    let deployments = json!({"uri": "ui://weft/deploy-status.html"});
    assert_eq!(refused(Surface::Keyless, "resources/read", deployments), (-32602, 200));
}

fn call(surface: Surface, tool: &str, arguments: &Value, able: &Value) -> Step {
    sent(surface, "tools/call", json!({"name": tool, "arguments": arguments}), able)
}

/// The inputs a call is held to are the same for both, and so are the words it is refused with.
#[test]
fn a_call_is_checked_as_a_client_of_before_has_it_checked() {
    let wrong = [
        ("create_project", json!({})),
        ("deploy", json!({"name": "shop", "nonsense": "x"})),
        ("deploy", json!({"name": "shop", "dry_run": "yes"})),
        ("list_projects", json!({"idempotency_key": "k"})),
    ];
    for (tool, arguments) in wrong {
        let before =
            json!({"id": 1, "method": "tools/call", "params": {"name": tool, "arguments": arguments}});
        let Step::Answer(before) = step_on(&before.to_string(), Surface::Http) else { panic!("{tool}") };
        let able = json!({"elicitation": {"form": {}, "url": {}}});
        let Step::Answer(now) = call(Surface::Http, tool, &arguments, &able) else { panic!("{tool}") };
        assert_eq!(now["result"]["content"], before["result"]["content"], "{tool}");
        assert_eq!(
            (&now["result"]["isError"], &now["result"]["resultType"]),
            (&json!(true), &json!("complete"))
        );
    }
    assert_eq!(refused(Surface::Http, "tools/call", json!({"name": "drop_tables"})), (-32602, 200));
    assert_eq!(refused(Surface::Http, "tools/call", json!({"name": KEYLESS_TOOLS[0].name})), (-32602, 200));
}

/// Where nobody has signed in, a team's tool leads to signing in, whatever is wrong with the call.
#[test]
fn a_teams_tool_leads_a_client_that_has_not_signed_in_to_sign_in() {
    let able = json!({"elicitation": {}});
    let Step::Call(called) = call(Surface::Keyless, "delete_project", &json!({}), &able) else { panic!() };
    assert!(called.ask.is_none() && called.op.mcp_tool == "delete_project");
}

/// `weft mcp` asks nobody and hands out no task: the person is at the terminal it runs in, and its program calls the API
/// itself.
#[test]
fn over_stdin_a_call_is_made_as_it_is_and_answered_whole() {
    let able = json!({"elicitation": {}, "extensions": {"io.modelcontextprotocol/tasks": {}}});
    let Step::Call(called) = call(Surface::Stdio, "deploy", &json!({"name": "shop"}), &able) else {
        panic!()
    };
    assert!(called.ask.is_none());
    assert!(called.started(&json!({"id": "rev_1", "status": "building"})).is_none());
    let done = called.finish(Err(crate::ApiError::new(ErrorCode::NotFound, "there is no project shop")));
    assert_eq!(done["result"]["resultType"], "complete");
    assert_eq!(done["result"]["content"][0]["text"], "there is no project shop (not_found)");
    assert_eq!(refused(Surface::Stdio, "tasks/get", json!({"taskId": "t"})), (-32601, 404));
    let Step::Answer(short) =
        call(Surface::Stdio, "connect_cloud", &json!({"provider": "hetzner", "token": "t"}), &able)
    else {
        panic!()
    };
    assert_eq!(
        short["result"]["isError"], true,
        "nothing is left out that nobody will be asked for: {short}"
    );
}

#[test]
fn a_task_is_only_for_a_client_that_knows_them() {
    let tasks = json!({"extensions": {"io.modelcontextprotocol/tasks": {}}});
    for method in ["tasks/get", "tasks/update", "tasks/cancel"] {
        let Step::Refused(no) = sent(Surface::Http, method, json!({"taskId": "t"}), &json!({})) else {
            panic!()
        };
        assert_eq!((no.status, &no.answer["error"]["code"]), (400, &json!(-32021)), "{method}");
        assert_eq!(no.answer["error"]["data"]["requiredCapabilities"], tasks);
        assert!(
            matches!(sent(Surface::Http, method, json!({"taskId": "t"}), &tasks), Step::Task(_)),
            "{method}"
        );
        let Step::Refused(nameless) = sent(Surface::Http, method, json!({}), &tasks) else { panic!() };
        assert_eq!((nameless.status, &nameless.answer["error"]["code"]), (400, &json!(-32602)), "{method}");
    }
}

/// A person is asked before every tool a client is told to be careful with, and before no other but one that leaves out a
/// choice of theirs: so the question and the mark never say two things of one tool.
#[test]
fn asks_before_what_is_marked_destructive_and_nothing_else() {
    for op in OPERATIONS {
        let given = |i: &&crate::Input| (i.name.to_owned(), if i.flag { json!(false) } else { json!("x") });
        let all: Map<String, Value> = op.inputs.iter().map(|i| given(&i)).collect();
        let Step::Call(called) =
            call(Surface::Http, op.mcp_tool, &Value::Object(all), &json!({"elicitation": {}}))
        else {
            panic!("{}", op.id)
        };
        assert_eq!(called.ask.is_some(), op.effect.does.for_good(), "{}", op.id);
    }
}
