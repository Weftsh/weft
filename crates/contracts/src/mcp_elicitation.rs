//! What a person is asked before a tool is called in their name, of a client that says it can ask them (MCP's
//! elicitation, inside an `input_required` answer). Three things, and no other: whether a tool that cannot be taken back
//! may run, with what it was given; a choice that is theirs, where the call leaves it out; and, for a secret the call
//! leaves out, that they give it on the dashboard's own page, so that no chat ever holds it.
//!
//! It is a courtesy between a person and the program that acts for them, never what keeps anyone out: a client that
//! cannot ask is not asked, and what a token may do is the API's to say (decision 0238).

use serde_json::{Map, Value, json};

use crate::mcp_revision::{Capabilities, marked};
use crate::mcp_words::quoted;
use crate::secrets::is_secret;
use crate::{Input, Operation};

/// The form's place among what a client is asked for, and in what it sends back.
const FORM: &str = "confirm";
/// The page's.
const PAGE: &str = "open_page";
/// Why the same is asked twice.
const AGAIN: &str =
    "Your last answer came too late, was used already, or was for another call, so you are asked again.";
/// The form's own field: whether to go on.
const YES: &str = "confirm";

/// The inputs that are a person's to choose, where a call leaves them out: where their servers run, and how many of them
/// they pay for at most. Neither is a secret, which no form may ask for.
const CHOICES: &[(&str, &[&str])] = &[("clouds.connect", &["region", "max_servers"])];

/// Where on the dashboard a secret is given, in place of an input of its operation.
struct SecretPage {
    op: &'static str,
    secret: &'static str,
    /// Its path and query, where `{name}` stands for the project's.
    path: &'static str,
    /// What the person does there.
    there: &'static str,
    /// The tool that says whether they have.
    then: &'static str,
}

const SECRET_PAGES: &[SecretPage] = &[
    SecretPage {
        op: "env.set",
        secret: "value",
        path: "/project/?name={name}&tab=variables",
        there: "set the variable",
        then: "list_env",
    },
    SecretPage {
        op: "clouds.connect",
        secret: "token",
        path: "/servers/",
        there: "connect the cloud account",
        then: "list_clouds",
    },
    SecretPage {
        op: "storage.connect",
        secret: "secret_access_key",
        path: "/team/?tab=storage",
        there: "connect the bucket",
        then: "show_storage",
    },
    SecretPage {
        op: "import.vercel",
        secret: "vercel_token",
        path: "/",
        there: "import the project from Vercel",
        then: "list_projects",
    },
];

/// What a call waits on a person for.
#[derive(Debug, Clone, PartialEq)]
pub enum Ask {
    /// To fill in a form: whether to go on, and what they choose.
    Form { message: String, choices: Vec<&'static Input>, confirm: bool },
    /// To give a secret on a page of the dashboard. The call itself is then never made.
    Page { message: String, url: String, then: &'static str },
}

/// What a person said to what they were asked.
#[derive(Debug, Clone, PartialEq)]
pub enum Said {
    /// Yes, with what they chose. It counts only beside a `requestState` of this server's own, made for this call.
    Yes(Map<String, Value>),
    No,
    /// Nothing yet, or nothing that answers it: they are asked.
    Nothing,
}

impl Ask {
    /// What to ask before `op` is called with `arguments`, of a client that can do what `client` says; `None` to go on.
    /// `dashboard` is where a person's browser reaches it, where one is served.
    pub(crate) fn before(
        op: &'static Operation,
        arguments: &Map<String, Value>,
        client: Capabilities,
        dashboard: Option<&str>,
    ) -> Option<Self> {
        if client.url
            && let Some(dashboard) = dashboard
            && let Some(page) = secret_page(op, arguments)
        {
            let url = page_url(dashboard, page.path, arguments)?;
            let message = format!(
                "Weft asks you to {} on its own page, so that no secret goes through this chat.{}",
                page.there,
                with(op, arguments)
            );
            return Some(Self::Page { message, url, then: page.then });
        }
        if !client.form {
            return None;
        }
        let choices = choices_left(op, arguments);
        let tried = arguments.get("dry_run") == Some(&Value::Bool(true));
        let confirm = op.effect.does.for_good() && !tried;
        if !confirm && choices.is_empty() {
            return None;
        }
        let message = format!(
            "Weft asks before `{}` is called for you. {}.{}",
            op.mcp_tool,
            op.summary,
            with(op, arguments)
        );
        Some(Self::Form { message, choices, confirm })
    }

    /// The inputs a call may leave out, as this asks for them.
    pub(crate) fn may_leave_out(&self, op: &'static Operation) -> Vec<&'static str> {
        match self {
            Self::Form { choices, .. } => choices.iter().map(|input| input.name).collect(),
            Self::Page { .. } => op.inputs.iter().map(|input| input.name).collect(),
        }
    }

    /// The answer that asks, with the state its client sends back; `again` where what they said before was of no use.
    pub(crate) fn as_result(&self, state: Option<&str>, again: bool) -> Value {
        let (key, params) = match self {
            Self::Form { message, choices, confirm } => {
                let message = if again { format!("{AGAIN} {message}") } else { message.clone() };
                (FORM, form(&message, choices, *confirm))
            }
            Self::Page { message, url, .. } => {
                (PAGE, json!({ "mode": "url", "message": message, "url": url }))
            }
        };
        let mut requests = Map::new();
        requests.insert(key.to_owned(), json!({ "method": "elicitation/create", "params": params }));
        let mut result = json!({ "inputRequests": requests });
        if let (Some(state), Some(fields)) = (state, result.as_object_mut()) {
            fields.insert("requestState".to_owned(), Value::from(state));
        }
        marked(result, "input_required")
    }

    /// What the person said, as their client passes it on.
    pub fn said(&self, responses: Option<&Map<String, Value>>) -> Said {
        let key = if matches!(self, Self::Form { .. }) { FORM } else { PAGE };
        let Some(response) = responses.and_then(|responses| responses.get(key)) else {
            return Said::Nothing;
        };
        match response.get("action").and_then(Value::as_str) {
            Some("accept") => {}
            Some("decline" | "cancel") => return Said::No,
            _ => return Said::Nothing,
        }
        let Self::Form { choices, confirm, .. } = self else { return Said::Yes(Map::new()) };
        let content = response.get("content");
        let field = |name: &str| content.and_then(|content| content.get(name));
        if *confirm {
            match field(YES) {
                Some(Value::Bool(true)) => {}
                Some(Value::Bool(false)) => return Said::No,
                _ => return Said::Nothing,
            }
        }
        let mut chosen = Map::new();
        for input in choices {
            match field(input.name).and_then(Value::as_str) {
                Some(value) if !value.trim().is_empty() => {
                    chosen.insert(input.name.to_owned(), Value::from(value.trim()));
                }
                _ => return Said::Nothing,
            }
        }
        Said::Yes(chosen)
    }
}

fn secret_page(op: &Operation, arguments: &Map<String, Value>) -> Option<&'static SecretPage> {
    SECRET_PAGES.iter().find(|page| page.op == op.id && !arguments.contains_key(page.secret))
}

/// `path` on the dashboard, with the project's name in it as a query takes it; `None` where the call names none.
fn page_url(dashboard: &str, path: &str, arguments: &Map<String, Value>) -> Option<String> {
    let dashboard = dashboard.trim_end_matches('/');
    if !path.contains("{name}") {
        return Some(format!("{dashboard}{path}"));
    }
    let name = arguments.get("name").and_then(Value::as_str)?;
    Some(format!("{dashboard}{}", path.replace("{name}", &crate::mcp_request::segment(name))))
}

fn choices_left(op: &'static Operation, arguments: &Map<String, Value>) -> Vec<&'static Input> {
    let theirs = CHOICES.iter().find(|(id, _)| *id == op.id).map_or(&[][..], |(_, names)| names);
    op.inputs
        .iter()
        .filter(|input| theirs.contains(&input.name) && !arguments.contains_key(input.name))
        .collect()
}

/// What the call was given, a line each, for the person to read before they say yes: never a secret.
fn with(op: &Operation, arguments: &Map<String, Value>) -> String {
    let mut lines = String::new();
    for input in op.inputs {
        let Some(value) = arguments.get(input.name) else { continue };
        let shown = match value {
            _ if is_secret(op.id, input.name) => "(a secret, not shown)".to_owned(),
            Value::String(text) => quoted(text),
            other => quoted(&other.to_string()),
        };
        lines.push_str(&format!("\n{}: {shown}", input.name));
    }
    if lines.is_empty() { lines } else { format!(" It is given:{lines}") }
}

fn form(message: &str, choices: &[&'static Input], confirm: bool) -> Value {
    let mut properties = Map::new();
    let mut required = Vec::new();
    for input in choices {
        let field =
            json!({ "type": "string", "title": input.name, "description": input.summary, "minLength": 1 });
        properties.insert(input.name.to_owned(), field);
        required.push(input.name);
    }
    if confirm {
        let field = json!({
            "type": "boolean",
            "title": "Yes, do this",
            "description": "Nothing is done until this is on",
            "default": false
        });
        properties.insert(YES.to_owned(), field);
        required.push(YES);
    }
    json!({
        "mode": "form",
        "message": message,
        "requestedSchema": { "type": "object", "properties": properties, "required": required }
    })
}

#[cfg(test)]
#[path = "mcp_elicitation_tests.rs"]
mod tests;
