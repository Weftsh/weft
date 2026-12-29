//! What an operation is: its method, path, CLI words, MCP tool and inputs. Every one is listed once in
//! `catalog::OPERATIONS`.

use crate::effect::Effect;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Method {
    Get,
    Post,
    Put,
    Delete,
}

impl Method {
    /// As HTTP writes it: `GET`.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Get => "GET",
            Self::Post => "POST",
            Self::Put => "PUT",
            Self::Delete => "DELETE",
        }
    }
}

/// The operation served at `method` and `path` (a route as the contract writes it, `/v1/projects/{name}`).
pub fn operation_at(method: &str, path: &str) -> Option<&'static Operation> {
    crate::OPERATIONS.iter().find(|op| op.method.as_str() == method && op.path == path)
}

/// The operation a request to `method` and a concrete `path` reaches (`/v1/projects/shop`, a query string and all):
/// each `{placeholder}` of an operation's path matches one segment, and where two match, the one with more of its
/// path written out wins.
pub fn operation_for(method: &str, path: &str) -> Option<&'static Operation> {
    let path = path.split('?').next().unwrap_or(path);
    let asked: Vec<&str> = path.split('/').collect();
    crate::OPERATIONS
        .iter()
        .filter(|op| op.method.as_str() == method)
        .filter(|op| {
            let theirs: Vec<&str> = op.path.split('/').collect();
            theirs.len() == asked.len()
                && theirs.iter().zip(&asked).all(|(t, a)| t == a || (t.starts_with('{') && !a.is_empty()))
        })
        .max_by_key(|op| op.path.split('/').filter(|segment| !segment.starts_with('{')).count())
}

/// One input an operation takes: a `{placeholder}` in its path, or else a field of its JSON body (`POST`,
/// `PUT`) or a query parameter (`GET`, `DELETE`). A value is text; a flag is on or off (`--dry-run` on the
/// command line, a boolean in an MCP tool and in a JSON body, `true` in a query string).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Input {
    pub name: &'static str,
    pub summary: &'static str,
    pub required: bool,
    /// Whether it is a flag, on or off, rather than a value.
    pub flag: bool,
}

impl Input {
    /// Whether it names one of the team's projects, wherever an operation takes it: `from` and `project` say nothing
    /// else, in any operation (a test over the contract holds it). A token's scope is asked about each project a
    /// request names, not only the path's (decision 0030), and the activity log says each.
    pub fn names_a_project(&self) -> bool {
        matches!(self.name, "from" | "project")
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Operation {
    /// Stable name: `projects.create`.
    pub id: &'static str,
    pub method: Method,
    /// Path with `{param}` placeholders: `/v1/projects/{name}`.
    pub path: &'static str,
    /// The CLI command's words after `weft`: `["projects", "create"]`.
    pub cli: &'static [&'static str],
    /// The MCP tool's name: `create_project`.
    pub mcp_tool: &'static str,
    /// What an MCP client shows a person in place of the tool's name: `Create a project`. Written by hand, in sentence case.
    pub title: &'static str,
    /// What calling it does: every operation says, and an MCP client is told (`mcp_annotations`).
    pub effect: Effect,
    /// One line for help text, docs and tool descriptions.
    pub summary: &'static str,
    /// What it takes. Inputs named in the path fill it; the rest form the JSON body.
    pub inputs: &'static [Input],
    /// What a token needs to be allowed it (decision 0030): every operation says, so none is open to an agent
    /// token by being forgotten.
    pub guard: Guard,
}

/// What an operation needs from the token that asks for it. People's and the operator's tokens may do
/// everything; an agent token may do what its scope reaches (decision 0030). An operation on a project names
/// it as `{name}` in its path. A guard decided by what the request says carries the name of the one input that decides
/// it, which its operation takes (a test holds that): the check reads that input alone, so nothing else a request says
/// can stand in for it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Guard {
    /// Any token: who it is.
    Anyone,
    /// The team's own things: members, servers, clouds, tokens, new projects, the activity log.
    Team,
    /// Reading a project.
    Read,
    /// Changing what production serves, or who may open it.
    Production,
    /// A deploy: production's when the branch this input names is the production branch, or it is left out.
    Branch(&'static str),
    /// A variable set: production's when the environments this input lists hold production, or it is left out.
    Environments(&'static str),
    /// One environment's variables: production's unless this input says preview.
    Environment(&'static str),
    /// A bypass token: production's when the scope this input names opens production.
    BypassScope(&'static str),
    /// Taking a bypass token back: production's unless the token this input names opens previews alone.
    // It holds the name of an input, no token.
    // ast-grep-ignore: secret-in-derived-debug
    BypassToken(&'static str),
    /// Queuing a background job: production's, as jobs run there; the one thing an app's own key may ask, for its
    /// own project (decision 0057).
    Jobs,
    /// A project's blobs: production's files, so production's, and an app's own production key may ask too, for its
    /// own project (decision 0058).
    Blobs,
    /// A folder uploaded to deploy (decision 0096), and its archive sent: any token that reaches the project, as an
    /// upload serves nothing until a deploy names it, and the deploy is held to its own branch.
    Upload,
    /// A one-off command (decision 0083): production's when it runs against production, as it does when this input,
    /// the deployment it runs against, is left out; a preview's otherwise.
    Run(&'static str),
    /// The control plane's own: the operator's token alone, as it spans every team (the agent rollout, decision
    /// 0069).
    Operator,
}

impl Guard {
    /// The one input the guard is decided by, for a guard what the request says decides.
    pub const fn decided_by(self) -> Option<&'static str> {
        match self {
            Guard::Branch(input)
            | Guard::Environments(input)
            | Guard::Environment(input)
            | Guard::BypassScope(input)
            | Guard::BypassToken(input)
            | Guard::Run(input) => Some(input),
            Guard::Anyone
            | Guard::Team
            | Guard::Operator
            | Guard::Read
            | Guard::Upload
            | Guard::Production
            | Guard::Jobs
            | Guard::Blobs => None,
        }
    }

    /// What a token needs, in a reader's words (decision 0030).
    pub const fn needs(self) -> &'static str {
        match self {
            Guard::Anyone => "any",
            Guard::Team => "a person's or the operator's; never an agent token",
            Guard::Operator => {
                "the operator's own, the control plane's `WEFT_TOKEN`; never a person's or an agent's"
            }
            Guard::Read | Guard::Upload => {
                "any that reaches the project, an agent token for its previews included"
            }
            Guard::Production => "one that reaches the project's production",
            Guard::Branch(_) => "one that reaches the project; production's for the production branch",
            Guard::Environments(_) => "one that reaches the project; production's when it sets production",
            Guard::Environment(_) => "one that reaches the project; production's for production's values",
            Guard::BypassScope(_) | Guard::BypassToken(_) => {
                "one that reaches the project; production's for a token that opens production"
            }
            Guard::Run(_) => {
                "one that reaches the project; production's unless the deployment named is a preview"
            }
            Guard::Jobs | Guard::Blobs => {
                "one that reaches the project's production, or its production app's own key (`WEFT_TOKEN`)"
            }
        }
    }
}

impl Operation {
    /// Whether `input` fills a `{placeholder}` in the path (rather than a body field or query parameter).
    pub fn in_path(&self, input: &str) -> bool {
        self.path.contains(&format!("{{{input}}}"))
    }

    /// Whether inputs outside the path go in the query string, as for `GET` and `DELETE`, which have no body.
    pub const fn uses_query(&self) -> bool {
        matches!(self.method, Method::Get | Method::Delete)
    }
}
