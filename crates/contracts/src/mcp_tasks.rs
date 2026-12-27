//! Tasks (MCP's `io.modelcontextprotocol/tasks`): what a call answers a client that can wait for it, in place of a
//! result that is not there yet. A task here is no work of the server's own: it stands for a deployment or a run, which
//! the store holds already and an operation reads, so nothing is kept for one, and one nobody asks after costs nothing
//! (decision 0238). What stands for it between a client and the server, and whose it is, is the control plane's to sign.

use serde_json::{Map, Value, json};
use weft_domain::Timestamp;

use crate::mcp::{answer, failure, said, tool_result};
use crate::mcp_revision::{Refused, marked};
use crate::{ApiError, OPERATIONS, Operation};

/// How long a task is good for after its call: longer than any build or command runs.
pub const GOOD_FOR_MS: u64 = 24 * 60 * 60 * 1_000;
/// How long a client is told to wait before it asks after one again.
const ASK_EVERY_MS: u64 = 5_000;

/// What is waited for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Waited {
    /// A deployment, until it is built or cannot be.
    Deployment,
    /// A command, until it ends.
    Run,
}

/// Which of them a call started: its project's name and its own id.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Following {
    pub waited: Waited,
    pub project: String,
    pub id: String,
}

/// How it stands, as the operation that reads it says.
#[derive(Debug, Clone, PartialEq)]
pub enum Standing {
    /// Still under way, with a word on it.
    Working(String),
    /// Ended: what the call answers, and whether what it started failed.
    Ended { answer: Value, failed: bool },
}

impl Following {
    /// What `op` started, as it `answered`; nothing where nothing is left to wait for, or it is no work to follow.
    pub(crate) fn started(op: &Operation, project: Option<&str>, answered: &Value) -> Option<Self> {
        let waited = match op.id {
            "deployments.create" => Waited::Deployment,
            "runs.create" => Waited::Run,
            _ => return None,
        };
        let text = |field: &str| answered.get(field).and_then(Value::as_str);
        let under_way = match waited {
            Waited::Deployment => text("status") == Some("building"),
            Waited::Run => matches!(text("state"), Some("queued" | "running")),
        };
        let (project, id) = (project?.to_owned(), text("id")?.to_owned());
        under_way.then_some(Self { waited, project, id })
    }

    /// The operation that says how it stands, asked with the client's own token each time: whoever may no longer read it
    /// there reads nothing of it here.
    #[must_use]
    pub fn reader(&self) -> Option<&'static Operation> {
        let id = match self.waited {
            Waited::Deployment => "deployments.list",
            Waited::Run => "runs.get",
        };
        OPERATIONS.iter().find(|op| op.id == id)
    }

    /// What that operation is given.
    #[must_use]
    pub fn asked(&self) -> Map<String, Value> {
        let mut asked = Map::new();
        asked.insert("name".to_owned(), Value::from(self.project.as_str()));
        if self.waited == Waited::Run {
            asked.insert("id".to_owned(), Value::from(self.id.as_str()));
        }
        asked
    }

    /// How it stands in what that operation answered; `None` where it is not there.
    #[must_use]
    pub fn standing(&self, answered: Value) -> Option<Standing> {
        let text = |value: &Value, field: &str| value.get(field).and_then(Value::as_str).map(str::to_owned);
        match self.waited {
            Waited::Deployment => {
                let Value::Array(all) = answered else { return None };
                let mine = all.into_iter().find(|d| text(d, "id").as_deref() == Some(self.id.as_str()))?;
                let status = text(&mine, "status")?;
                Some(match status.as_str() {
                    "building" => {
                        Standing::Working(text(&mine, "waits").unwrap_or_else(|| "building".to_owned()))
                    }
                    _ if mine.get("going_live") == Some(&Value::Bool(true)) => {
                        Standing::Working("going live".to_owned())
                    }
                    _ => Standing::Ended { answer: mine, failed: status == "failed" },
                })
            }
            Waited::Run => {
                let state = answered.get("run").and_then(|run| text(run, "state"))?;
                Some(match state.as_str() {
                    "queued" | "running" => Standing::Working(state),
                    _ => Standing::Ended { answer: answered, failed: state == "failed" },
                })
            }
        }
    }
}

/// `tasks/get`, `tasks/update` or `tasks/cancel`, of a client that knows tasks.
#[derive(Debug)]
pub struct TaskCall {
    pub(crate) id: Value,
    pub method: TaskMethod,
    /// The task, as the client was given it: nothing about it is known until its signature is checked.
    pub task: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TaskMethod {
    Get,
    /// `tasks/update` and `tasks/cancel`, which are answered that they came. No task here asks for anything, and nothing
    /// takes back a build or a command once it has started: the client stops waiting, and what it waited for goes on.
    Acknowledge,
}

/// A task's own name and its two times.
#[derive(Debug, Clone, Copy)]
pub struct Told<'a> {
    pub task: &'a str,
    pub created: Timestamp,
    pub now: Timestamp,
}

impl Told<'_> {
    fn fields(self, status: &str, word: &str) -> Value {
        json!({
            "taskId": self.task,
            "status": status,
            "statusMessage": word,
            "createdAt": self.created.iso8601(),
            "lastUpdatedAt": self.now.iso8601(),
            "ttlMs": GOOD_FOR_MS,
            "pollIntervalMs": ASK_EVERY_MS
        })
    }

    /// The answer of the call that started it.
    pub(crate) fn in_place_of_a_result(self) -> Value {
        marked(self.fields("working", "started"), "task")
    }
}

impl TaskCall {
    /// How what it stands for stands. A build or a command that failed is a task that ended, whose result says so:
    /// the call was made, and this is what it answers.
    #[must_use]
    pub fn stands(self, told: Told<'_>, following: &Following, standing: Standing) -> Value {
        let result = match standing {
            Standing::Working(word) => told.fields("working", &word),
            Standing::Ended { answer, failed } => {
                let strangers = following.reader().is_some_and(|op| op.effect.strangers);
                let mut result = tool_result(&answer, strangers);
                let mut task = told.fields("completed", if failed { "it failed" } else { "done" });
                if let Some(fields) = result.as_object_mut() {
                    fields.insert("isError".to_owned(), Value::from(failed));
                }
                if let Some(fields) = task.as_object_mut() {
                    fields.insert("result".to_owned(), marked(result, "complete"));
                }
                task
            }
        };
        answer(self.id, marked(result, "complete"))
    }

    #[must_use]
    pub fn acknowledged(self) -> Value {
        answer(self.id, marked(json!({}), "complete"))
    }

    /// The answer for one that is not this client's, or is no more: which of them is not said.
    #[must_use]
    pub fn unknown(self) -> Value {
        Refused::params(&self.id, "no task of yours has this id, or it is over").answer
    }

    /// What the API said where it could not say how the task stands: too many requests, or no answer just now.
    #[must_use]
    pub fn could_not(self, error: &ApiError) -> Value {
        const INTERNAL: i64 = -32603;
        failure(self.id, INTERNAL, &said(error))
    }
}

#[cfg(test)]
#[path = "mcp_tasks_tests.rs"]
mod tests;
