//! What the router and the agent beside it say to each other about freezing and waking apps (decision 0017):
//! one JSON object per line, over the Unix socket `<data>/agent.sock`. Every command carries the router's
//! boot; the agent ignores a freeze or wake from a boot older than the last hello it answered, and one that
//! reaches it before any hello since it started (it restarted) is answered `unheard`, for the router to say hello
//! again and ask once more (`specs/tla/FreezeWake.tla`). The router also hands the agent the DNS-01 values it
//! proves the previews wildcard with, for the agent to have the control plane publish (decision 0101): those carry
//! no boot, since publishing a value twice, or taking back one already gone, does no harm.
//!
//! What the router says of itself goes over a socket of its own, `<data>/lines.sock`, which is there only while the
//! server is switched on (decision 1336): one [`RouterLine`] a datagram, which nobody answers.

use serde::{Deserialize, Serialize};
use weft_domain::log_line::{Level, LogLine, Origin, Program};
use weft_domain::{SaidVersion, Timestamp};

use crate::weft_lines::{WeftField, WeftLine, whole_words};

/// The agent's socket, in its data directory.
pub const AGENT_SOCKET: &str = "agent.sock";
/// The datagram socket the agent takes the router's own lines from, in its data directory. None: they are not asked for.
pub const LINES_SOCKET: &str = "lines.sock";
/// The most bytes of one line of Weft's own on a server, its fields included, and of the datagram a router's goes in.
pub const LARGEST_LINE: usize = 16 * 1024;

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

/// One line of the router's own. Two routers send them while one takes over from the other, so each names its release.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RouterLine {
    pub release: SaidVersion,
    #[serde(flatten)]
    pub line: WeftLine,
}

impl RouterLine {
    /// The line in `datagram`, to be cleaned before it goes anywhere. None when it is not one, or no module of the
    /// router's wrote it: where apps run as plain processes, one of them can write to the socket too.
    pub fn read(datagram: &[u8]) -> Option<LogLine> {
        let Self { release, line } = serde_json::from_slice(datagram).ok()?;
        let field = |field: WeftField| (field.name.to_string(), field.value.into());
        Some(LogLine {
            at: Timestamp::from_millis(line.at),
            level: Level::parse(&line.level)?,
            origin: Origin::of_server(Program::Router, &line.module, &release)?,
            request_id: None,
            message: whole_words(line.message),
            fields: line.fields.into_iter().map(field).collect(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_routers_line_is_one_object_with_its_release_in_it() {
        let said = r#"{"release":"0.1.2","at":900,"level":"warn","module":"weft_router::proxy","message":"an app did not answer","fields":[{"name":"project","value":"prj_1"},{"name":"status","value":502}]}"#;
        let line: RouterLine = serde_json::from_str(said).unwrap();
        assert_eq!((line.release.as_str(), line.line.at, line.line.fields.len()), ("0.1.2", 900, 2));
        assert_eq!(serde_json::to_string(&line).unwrap(), said);
        let read = RouterLine::read(said.as_bytes()).unwrap().leaving();
        assert_eq!(
            (read.program(), read.module(), read.release(), read.message()),
            (Program::Router, "weft_router::proxy", "0.1.2", "an app did not answer")
        );
        for other in [
            said.replace("weft_router", "weft_agent"),
            said.replace("warn", "loud"),
            said.replace("900", "\"now\""),
            said.replace("}]}", "}]"),
            String::new(),
        ] {
            assert_eq!(RouterLine::read(other.as_bytes()), None, "{other}");
        }
    }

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
