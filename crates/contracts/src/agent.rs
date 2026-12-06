//! What agents and the control plane say to each other (`docs/decisions/0003-agent-transport.md`). These are
//! not user operations, so they are not in `OPERATIONS`; `AGENT_ROUTES` lists them for the routing test.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use weft_domain::{Job, JobKind, RepoToken};

use crate::operations::Method;

/// Every route an agent calls: (method, path).
pub const AGENT_ROUTES: &[(Method, &str)] = &[
    (Method::Get, "/v1/agent/routes"),
    (Method::Post, "/v1/agent/claim"),
    (Method::Post, "/v1/agent/jobs/{id}/renew"),
    (Method::Post, "/v1/agent/jobs/{id}/report"),
    (Method::Post, "/v1/agent/deliveries/claim"),
    (Method::Post, "/v1/agent/deliveries/{id}/report"),
    (Method::Post, "/v1/agent/logs"),
    (Method::Post, "/v1/agent/metrics"),
    (Method::Post, "/v1/agent/disk"),
    (Method::Post, "/v1/agent/smoke-tests"),
    (Method::Get, "/v1/agent/storage"),
];

/// Routes others call that are not user operations either: GitHub's webhook and Stripe's (decision 0087), each
/// authenticated by its signature.
pub const WEBHOOK_ROUTES: &[(Method, &str)] =
    &[(Method::Post, "/v1/webhooks/github"), (Method::Post, "/v1/webhooks/stripe")];

/// Who is calling: the server the agent runs on, and the agent's version.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentHello {
    pub server: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    /// The server's memory, which placement weighs (decision 0024); absent from an agent that cannot tell.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub memory_mb: Option<u64>,
    /// The server's processors, which the autoscaler weighs its apps' CPU against (decision 0093); absent from an
    /// agent that cannot tell.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cpus: Option<u32>,
    /// The server's public address, which DNS points its apps' names at (decision 0050); absent from an agent
    /// that cannot tell.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub address: Option<core::net::IpAddr>,
    /// The id of the agent's data folder, made when the folder was: a server that loses its folder has a new one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub folder: Option<String>,
    /// Revisions routed to this server that it has no build for, to be built again here (decision 0036).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub missing: Vec<MissingBuild>,
    /// On a claim: how long the control plane may hold it while there is nothing to do (decision 0043), at most
    /// `MAX_HOLD_SECONDS`; absent, it is answered at once.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wait_seconds: Option<u64>,
    /// On a held claim: the `ETag` of the routing table the agent has, so a table that has moved since is
    /// answered at once.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub routes: Option<String>,
    /// The agent can take a release itself (decision 0069): it was built with Weft's release key and runs from
    /// the releases folder. Only such servers are moved by an agent rollout.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub updates_itself: bool,
    /// The server's router has stopped answering: it has not written its load report for 15 s (decision 0086). An
    /// edge server that says so gives up the edge address.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub router_down: bool,
    /// The server can add an edge address to itself: the root unit that does it is installed (decision 0086).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub edge_ready: bool,
    /// The release this server last went back from, and why: it would not start, or could not be fetched or
    /// checked. Said on every call until the server next takes a release.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub went_back: Option<WentBack>,
    /// How far this server has got with each move its routing table gives it a part in (decision 0071).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub moves: Vec<crate::MoveReport>,
    /// The agent runs one-off commands (decision 0083): only such an agent is handed a run.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub runs: bool,
}

/// A release a server tried and went back from, with why.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WentBack {
    pub version: String,
    pub why: String,
}

/// The longest a claim is held (decision 0043): a server counts as offline after a minute without one.
pub const MAX_HOLD_SECONDS: u64 = 20;

/// A revision a server is routed to and has no build for.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct MissingBuild {
    pub project: String,
    pub revision: String,
}

/// Who asks for the routing table: a server gets the routes of the apps placed on it, and of apps placed
/// nowhere yet (decision 0024).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RoutesFor {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub server: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Report {
    pub server: String,
    pub succeeded: bool,
    /// Why it failed, in a line a person can act on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
    /// What the build's configuration asked for that Weft did not do, one line each.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub warnings: Vec<String>,
    /// The commit it built, once it had the code: a deploy of a branch learns which commit that was.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub commit: Option<String>,
    /// What skipped it, when the project's own rules did (decision 0068). `succeeded` is false beside it, and
    /// `detail` says the same, so a control plane from before skipped deploys fails it rather than put a build
    /// that was never made live.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub skipped: Option<String>,
    /// What the build found it runs, when it succeeded (decision 0080).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub running: Option<weft_domain::Running>,
    /// A run's exit code, when its command ran to its end (decision 0083); absent, `detail` says why it did not.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exit_code: Option<i32>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Work {
    Build {
        project: String,
        revision: String,
        /// `owner/name` on GitHub.
        repo: String,
        branch: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        commit: Option<String>,
        /// The project's variables for the environment this branch builds in, for the build and the app.
        #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
        env: BTreeMap<String, String>,
        /// Where in the repository the project lives (`web/site`); the root when absent.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        root: Option<String>,
        /// Whether this is the production branch's build, which starts as many replicas as production runs.
        #[serde(default)]
        production: bool,
        /// Started by a push, so the project's own rules (vercel.json's `git.deploymentEnabled` and
        /// `ignoreCommand`) may skip it (decision 0068). A deploy someone asked for, and a rebuild, build whatever
        /// they say.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        pushed: bool,
        /// What a private repository is read with: a token GitHub gave for this repository alone, for an hour,
        /// through the team's installation of Weft's GitHub App (decision 0045). Absent, it is cloned as anyone
        /// would. `Debug` never shows it.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        token: Option<RepoToken>,
        /// For a rebuild, the runtime the revision's first build ran on, which it is built on again (decision 0090).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        toolchain: Option<weft_domain::Toolchain>,
    },
    /// A command to run once against a deployment this server has the build of (decision 0083), in a copy of the
    /// build, with the variables the server kept for it when it was built. Handed only to an agent that says it
    /// takes runs.
    Run { project: String, revision: String, command: String },
}

/// A job handed to an agent. Renew well inside `lease_seconds`, or another server may take it over.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AssignedJob {
    pub id: String,
    pub work: Work,
    pub lease_seconds: u64,
}

impl AssignedJob {
    pub fn of(job: &Job, lease_seconds: u64, env: BTreeMap<String, String>) -> Self {
        let work = match &job.kind {
            JobKind::Build { project, revision, repo, branch, environment, commit, root, pushed, again } => {
                Work::Build {
                    project: project.to_string(),
                    revision: revision.to_string(),
                    repo: repo.to_string(),
                    branch: branch.clone(),
                    commit: commit.clone(),
                    env,
                    root: root.as_ref().map(ToString::to_string),
                    production: *environment == weft_domain::EnvTarget::Production,
                    pushed: *pushed && again.is_none(),
                    token: None,
                    toolchain: None,
                }
            }
            JobKind::Run { project, revision, command, .. } => Work::Run {
                project: project.to_string(),
                revision: revision.to_string(),
                command: command.to_string(),
            },
        };
        Self { id: job.id.to_string(), work, lease_seconds }
    }

    /// The job, built on `ran` (a rebuild's first build's runtime), when it is a build.
    #[must_use]
    pub fn on_toolchain(mut self, ran: Option<weft_domain::Toolchain>) -> Self {
        if let Work::Build { toolchain, .. } = &mut self.work {
            *toolchain = ran;
        }
        self
    }

    /// The job, with the token its repository is read with.
    #[must_use]
    pub fn with_token(mut self, given: Option<RepoToken>) -> Self {
        if let Work::Build { token, .. } = &mut self.work {
            *token = given;
        }
        self
    }
}

/// The answer to a claim: a job, or nothing to do yet.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Claimed {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub job: Option<AssignedJob>,
    /// A held claim answered early because the agent's routing table has moved: read it again, and claim again.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub changed: bool,
    /// Move the agent to a release, or back from one (decision 0069): given with no job, so the agent is idle.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub update: Option<crate::agents::Update>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RouteEnvironment {
    Production,
    Preview,
}

/// One hostname the router answers, and the build behind it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HostRoute {
    pub host: String,
    pub project: String,
    pub revision: String,
    pub environment: RouteEnvironment,
    /// How long the app may go without a request before the router freezes it (decision 0017); never when
    /// absent. Previews freeze, production stays on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub freeze_after_seconds: Option<u64>,
    /// The asking server's part in moving this route's app, while it moves (decision 0071).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub moving: Option<crate::RouteMove>,
}

/// What every router should serve: production for each project, and the latest ready build of each branch;
/// the digests of the bypass tokens that open each project's previews; and how people sign in to them.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RoutingTable {
    pub routes: Vec<HostRoute>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub bypass: Vec<crate::BypassDigest>,
    /// How people sign in to previews; absent while the control plane offers no GitHub sign-in.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sign_in: Option<crate::PreviewSignIn>,
    /// Each project's access policy, when it is not the default (team members, production public).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub access: Vec<crate::ProjectAccess>,
    /// Each project's firewall, when it refuses anyone or limits anyone (decision 0056).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub firewalls: Vec<crate::ProjectFirewall>,
    /// The public key the control plane signs grants and share links with (`ed25519:<hex>`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key: Option<String>,
    /// The team's servers forwarding requests here for apps that moved here, through their forwarding windows: the
    /// visitor a request names in `X-Forwarded-For` is believed from these addresses (decision 0071).
    /// Also the team's edge servers, which pass on every request for the team (decision 0086).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub forwarders: Vec<core::net::IpAddr>,
    /// This server's part in its team's edge, while the edge names it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub edge: Option<crate::EdgeRole>,
}

/// Where each running app listens on this server, from the agent to the router beside it
/// (`<data>/upstreams.json`): `<project>/<revision>` to the addresses of its healthy replicas
/// (`127.0.0.1:<port>`, decision 0035). A single address, as an agent before replicas wrote it, reads as one.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Upstreams {
    #[serde(deserialize_with = "one_or_many")]
    pub upstreams: std::collections::BTreeMap<String, Vec<String>>,
    /// Grows with every change the agent writes, so it can tell what the router has loaded.
    #[serde(default)]
    pub generation: u64,
}

impl Upstreams {
    pub fn key(project: &str, revision: &str) -> String {
        format!("{project}/{revision}")
    }
}

/// What the router saw, for the agent beside it (`<data>/load.json`, decision 0035), written every second.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RouterLoad {
    /// The generation of the upstreams the router was sending to when it wrote this.
    pub generation: u64,
    /// When it wrote this, in milliseconds since the Unix epoch.
    pub at: u64,
    /// For each app (`<project>/<revision>`), the most requests it had in flight at once since the last report.
    #[serde(default)]
    pub peaks: std::collections::BTreeMap<String, u32>,
    /// Requests in flight now, by replica address.
    #[serde(default)]
    pub in_flight: std::collections::BTreeMap<String, u32>,
    /// The apps (`<project>/<revision>`) the router may still send a request to: those its routing table names,
    /// and those a request has been matched to and not yet sent on. The agent keeps a revision's replicas
    /// published until the router has let go of it (`specs/tla/Replicas.tla`).
    #[serde(default)]
    pub routed: std::collections::BTreeSet<String>,
    /// Each app's minute in progress and the four before it, as the router counted them (decision 0054).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub minutes: Vec<crate::RouterMinute>,
}

/// Reads each app's addresses as a list, or as one address.
fn one_or_many<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<std::collections::BTreeMap<String, Vec<String>>, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum OneOrMany {
        One(String),
        Many(Vec<String>),
    }
    let read: std::collections::BTreeMap<String, OneOrMany> = Deserialize::deserialize(deserializer)?;
    Ok(read
        .into_iter()
        .map(|(key, value)| match value {
            OneOrMany::One(address) => (key, vec![address]),
            OneOrMany::Many(addresses) => (key, addresses),
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use weft_domain::{JobId, Lease, ProjectId, RepoRef, RevisionId, Timestamp};

    use super::*;

    fn job() -> Job {
        let kind = JobKind::Build {
            project: ProjectId::parse("prj_secret").unwrap(),
            revision: RevisionId::parse("rev_1").unwrap(),
            repo: RepoRef::parse("acme/secret").unwrap(),
            branch: "main".to_owned(),
            environment: weft_domain::EnvTarget::Production,
            commit: None,
            root: None,
            pushed: false,
            again: None,
        };
        Job {
            id: JobId::parse("job_1").unwrap(),
            kind,
            lease: Lease::new(3, 10),
            created_at: Timestamp::from_millis(0),
        }
    }

    #[test]
    fn a_jobs_token_goes_to_the_server_and_never_into_debug() {
        let token = RepoToken::new("ghs_reads-acme-secret", Timestamp::from_millis(1_796_295_600_000));
        let assigned = AssignedJob::of(&job(), 60, BTreeMap::new()).with_token(Some(token));
        let wire = serde_json::to_value(&assigned).unwrap();
        assert_eq!(
            wire["work"]["token"],
            serde_json::json!({ "token": "ghs_reads-acme-secret", "expires_at": 1_796_295_600_000_u64 })
        );
        assert_eq!(serde_json::from_value::<AssignedJob>(wire).unwrap(), assigned);
        assert!(!format!("{assigned:?}").contains("ghs_"), "{assigned:?}");
        let anonymous = serde_json::to_value(AssignedJob::of(&job(), 60, BTreeMap::new())).unwrap();
        assert!(anonymous["work"].get("token").is_none(), "{anonymous}");
    }
}
