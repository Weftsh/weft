//! What a client of MCP's newest revision (2026-07-28) is answered: what this server offers, said to whoever asks
//! instead of in a handshake; the tools, with the page that draws what one answers; those pages and the skills, as
//! resources; and a tool's call, with what a person is asked first (decision 0238).

use serde_json::{Map, Value, json};

use crate::mcp::{
    KeylessCall, Named, Step, Surface, ToolCall, answer, instructions, listed, named, refused_on, taken_from,
};
use crate::mcp_elicitation::Ask;
use crate::mcp_request::{check_inputs, check_inputs_but, check_keyless_inputs, tool_error, writes};
use crate::mcp_revision::{
    Capabilities, INVALID_PARAMS, Refused, TASKS, complete, for_everyone, for_its_caller, versions,
};
use crate::mcp_tasks::{TaskCall, TaskMethod};
use crate::{mcp_apps, mcp_skills, read_only};

/// What the server says of itself beside its instructions, where a client can read the skills.
const PLAYBOOKS: &str = "Playbooks for deploying a repository, and for moving an app here from Vercel, Railway or Coolify, are \
     this server's skills: `skills/list`.";

/// Reads one request of the newest revision, whose version and headers are already found sound.
pub(crate) fn step(
    id: Value,
    method: &str,
    request: &mut Value,
    surface: Surface,
    client: Capabilities,
    dashboard: Option<&str>,
) -> Step {
    let whole = |result: Value| Ok(for_everyone(result));
    let uri = |request: &Value| {
        request.pointer("/params/uri").and_then(Value::as_str).map(str::to_owned).unwrap_or_default()
    };
    let result = match method {
        "server/discover" => whole(discover(surface)),
        "tools/list" => Ok(offered(surface, json!({ "tools": tools(surface) }))),
        "resources/list" => Ok(offered(surface, json!({ "resources": resources(surface) }))),
        "resources/templates/list" => whole(json!({ "resourceTemplates": [] })),
        "resources/read" => {
            let uri = uri(request);
            read(&uri, surface).map(for_everyone).ok_or_else(|| format!("no resource is at `{uri}`"))
        }
        "skills/list" => whole(
            json!({ "skills": mcp_skills::SKILLS.iter().map(mcp_skills::as_entry).collect::<Vec<_>>() }),
        ),
        "skills/get" => {
            let uri = uri(request);
            mcp_skills::at(&uri)
                .map(|skill| for_everyone(json!({ "skill": mcp_skills::as_entry(skill) })))
                .ok_or_else(|| format!("no skill is at `{uri}`"))
        }
        "tools/call" => return call(id, request.get_mut("params"), surface, client, dashboard),
        "tasks/get" | "tasks/update" | "tasks/cancel" if surface == Surface::Http => {
            return task(id, method, request, client);
        }
        _ => return Step::Refused(Refused::no_such_method(&id, method)),
    };
    match result {
        Ok(result) => Step::Answer(answer(id, result)),
        Err(why) => Step::Refused(Refused::params(&id, &why)),
    }
}

/// A list of what `surface` offers. At one address, what a client signed in is offered goes by its token, so nobody may keep
/// one client's list for another's (decision 0241).
fn offered(surface: Surface, list: Value) -> Value {
    match surface {
        Surface::Http | Surface::Reader => for_its_caller(list),
        Surface::Stdio | Surface::Keyless => for_everyone(list),
    }
}

fn discover(surface: Surface) -> Value {
    let mut extensions = Map::new();
    extensions.insert("io.modelcontextprotocol/skills".to_owned(), json!({}));
    extensions.insert("io.modelcontextprotocol/ui".to_owned(), json!({ "mimeTypes": [mcp_apps::MIME] }));
    if surface == Surface::Http {
        extensions.insert(TASKS.to_owned(), json!({}));
    }
    let said = instructions(surface).map_or_else(|| PLAYBOOKS.to_owned(), |all| format!("{all} {PLAYBOOKS}"));
    json!({
        "supportedVersions": versions(),
        "capabilities": { "tools": {}, "resources": {}, "extensions": extensions },
        "instructions": said
    })
}

/// The tools as before, each one a page can draw naming that page: said to every client, as one that draws no pages
/// passes over it.
fn tools(surface: Surface) -> Vec<Value> {
    let mut tools = listed(surface);
    for tool in &mut tools {
        let page = tool.get("name").and_then(Value::as_str).and_then(|name| mcp_apps::drawing(name, surface));
        if let (Some(page), Some(tool)) = (page, tool.as_object_mut()) {
            tool.insert("_meta".to_owned(), json!({ "ui": { "resourceUri": page.uri } }));
        }
    }
    tools
}

fn resources(surface: Surface) -> Vec<Value> {
    let pages = mcp_apps::on(surface).map(mcp_apps::as_resource);
    pages.chain(mcp_skills::SKILLS.iter().map(mcp_skills::as_resource)).collect()
}

fn read(uri: &str, surface: Surface) -> Option<Value> {
    mcp_apps::at(uri, surface)
        .map(mcp_apps::contents)
        .or_else(|| mcp_skills::at(uri).map(mcp_skills::contents))
        .map(|contents| json!({ "contents": [contents] }))
}

fn call(
    id: Value,
    mut params: Option<&mut Value>,
    surface: Surface,
    client: Capabilities,
    dashboard: Option<&str>,
) -> Step {
    let responses = match taken_from(&mut params, "inputResponses") {
        Some(Value::Object(responses)) => Some(responses),
        _ => None,
    };
    let state = match taken_from(&mut params, "requestState") {
        Some(Value::String(state)) => Some(state),
        _ => None,
    };
    let (tool, arguments) = match named(&mut params, surface) {
        Ok(named) => named,
        Err(name) => {
            return Step::Refused(Refused::params(&id, &format!("there is no tool called `{name}`")));
        }
    };
    let checked = match tool {
        Named::Keyless(tool) => match check_keyless_inputs(tool, &arguments) {
            Ok(()) => return Step::Keyless(KeylessCall::new(id, tool, arguments, true)),
            Err(refused) => Err(refused),
        },
        // Its sender is told to sign in, and of nothing else.
        Named::Operation(op) if surface == Surface::Keyless => {
            return Step::Call(ToolCall::new(id, op, arguments));
        }
        Named::Operation(op) if refused_on(surface, op) => Err(tool_error(read_only::ONLY_READS)),
        Named::Operation(op) => {
            let ask =
                (surface == Surface::Http).then(|| Ask::before(op, &arguments, client, dashboard)).flatten();
            let checked = match &ask {
                Some(ask) => {
                    check_inputs_but(&ask.may_leave_out(op), op.mcp_tool, op.inputs, writes(op), &arguments)
                }
                None => check_inputs(op.mcp_tool, op.inputs, writes(op), &arguments),
            };
            checked.map(|()| (op, ask))
        }
    };
    match checked {
        Ok((op, ask)) => {
            let call = ToolCall::new(id, op, arguments);
            Step::Call(call.of_the_newest(ask, responses, state, client.tasks && surface == Surface::Http))
        }
        Err(refused) => Step::Answer(answer(id, complete(refused))),
    }
}

fn task(id: Value, method: &str, request: &Value, client: Capabilities) -> Step {
    if !client.tasks {
        return Step::Refused(Refused::needs_extension(&id, TASKS));
    }
    let Some(task) = request.pointer("/params/taskId").and_then(Value::as_str) else {
        return Step::Refused(Refused::malformed(
            &id,
            INVALID_PARAMS,
            &format!("`{method}` takes a `taskId`"),
        ));
    };
    let method = if method == "tasks/get" { TaskMethod::Get } else { TaskMethod::Acknowledge };
    Step::Task(TaskCall { task: task.to_owned(), id, method })
}

#[cfg(test)]
#[path = "mcp_newest_tests.rs"]
mod tests;
