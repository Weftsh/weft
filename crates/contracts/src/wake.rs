//! What the router and the agent beside it say to each other about freezing and waking apps (decision 0017):
//! one JSON object per line, over the Unix socket `<data>/agent.sock`. Every command carries the router's
//! boot; the agent ignores a freeze or wake from a boot older than the last hello it answered, and one that
//! reaches it before any hello since it started (it restarted) is answered `unheard`, for the router to say hello
//! again and ask once more (`specs/tla/FreezeWake.tla`). The router also hands the agent the DNS-01 values it
//! proves the previews wildcard with, for the agent to have the control plane publish (decision 0101): those carry
//! no boot, since publishing a value twice, or taking back one already gone, does no harm.

use serde::{Deserialize, Serialize};

/// The agent's socket, in its data directory.
pub const AGENT_SOCKET: &str = "agent.sock";

/// The key the agent's own requests to the router carry (its crons), kept in the data directory where no app
/// can read it (decision 0056): the router lets a request from this server with it past a project's firewall.
pub const LOCAL_KEY_FILE: &str = "local-key";
/// The header that key goes in; the router takes it off before an app sees the request.
pub const LOCAL_KEY_HEADER: &str = "x-weft-local-key";

/// On the router's answer to an uptime check, or to the agent's look after a release: the app is asleep, and was left
/// so (decision 0055).
pub const FROZEN_HEADER: &str = "x-weft-frozen";

/// From the router. `app` is `<project>/<revision>`, as in `upstreams.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "command", rename_all = "snake_case")]
pub enum AgentCommand {
    /// A router that just started: from now on, only its commands count.
    Hello { boot: String },
    /// Record the app frozen, then stop its processes.
    Freeze { boot: String, app: String },
    /// Start the app's processes, then clear the record; answered once its web process listens.
    Wake { boot: String, app: String },
    /// Have the control plane publish `value` at `name`, a DNS-01 challenge's name; answered once it is published.
    Publish { name: String, value: String },
    /// Have the control plane take `value` back out of `name`.
    TakeBack { name: String, value: String },
}

/// From the agent.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "answer", rename_all = "snake_case")]
pub enum AgentAnswer {
    /// To a hello: the apps frozen now.
    Hello {
        frozen: Vec<String>,
    },
    /// The freeze or wake is done, or the value is published or taken back.
    Done,
    /// A command of a router boot that is gone: nothing was done.
    Stale,
    /// No router has said hello to this agent since it started (it restarted): nothing was done. The router says
    /// hello again, then sends the command once more.
    Unheard,
    Failed {
        reason: String,
    },
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn says_each_command_on_one_line() {
        let wake = AgentCommand::Wake { boot: "b1".to_owned(), app: "prj_1/rev_2".to_owned() };
        let line = serde_json::to_string(&wake).unwrap();
        assert_eq!(line, r#"{"command":"wake","boot":"b1","app":"prj_1/rev_2"}"#);
        assert_eq!(serde_json::from_str::<AgentCommand>(&line).unwrap(), wake);
        let answer: AgentAnswer = serde_json::from_str(r#"{"answer":"hello","frozen":["p/r"]}"#).unwrap();
        assert_eq!(answer, AgentAnswer::Hello { frozen: vec!["p/r".to_owned()] });
        assert_eq!(serde_json::to_string(&AgentAnswer::Unheard).unwrap(), r#"{"answer":"unheard"}"#);
    }
}
