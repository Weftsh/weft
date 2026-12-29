//! What agents and the control plane say to each other (`docs/decisions/0003-agent-transport.md`). These are
//! not user operations, so they are not in `OPERATIONS`; `AGENT_ROUTES` lists them for the routing test.
//!
//! What travels here passes over a field it does not know, both ways, where a request to an operation is refused for
//! one (decision 0030): agents and the control plane move to a release at different times (the agent rollout), so each
//! hears from one that is newer. Nothing judges an agent's call by a field of its body, only by the key it carries.

use std::collections::BTreeMap;
use std::num::NonZeroU64;

use serde::{Deserialize, Serialize};
use weft_domain::{OneLine, SaidReason, SaidVersion};

use crate::bounded::{First, Name, Text};
use crate::operations::Method;
pub use crate::router_files::{RouterLoad, Upstreams};
pub use crate::work::{AssignedJob, Work};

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
    crate::hygiene::HYGIENE_ROUTE,
    crate::weft_lines::WEFT_LINES_ROUTE,
    crate::gone_builds::GONE_BUILDS_ROUTE,
    crate::app_states::APPS_ROUTE,
    (Method::Post, "/v1/agent/smoke-tests"),
    (Method::Get, "/v1/agent/storage"),
    crate::seals::SEAL_ROUTE,
    crate::uploads::FETCH_ROUTE,
    crate::challenges::KEEP_ROUTE,
    crate::challenges::TAKE_BACK_ROUTE,
];

/// Routes others call that are not user operations either: GitHub's webhook and Stripe's (decision 0087), each
/// authenticated by its signature.
pub const WEBHOOK_ROUTES: &[(Method, &str)] =
    &[(Method::Post, "/v1/webhooks/github"), (Method::Post, "/v1/webhooks/stripe")];

/// Who is calling: the server the agent runs on, and the agent's version.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentHello {
    pub server: Name,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<SaidVersion>,
    /// The server's memory, which placement weighs (decision 0024); absent from an agent that cannot tell.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub memory_mb: Option<u64>,
    /// The server's processors, which the autoscaler weighs its apps' CPU against (decision 0093); absent from an
    /// agent that cannot tell.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cpus: Option<u32>,
    /// The kind of the server's processor, `x86_64` or `aarch64` (decision 0094): no build made on one kind is handed
    /// to a server of the other. Absent from an agent from before it; a kind the control plane does not know is taken
    /// as not said.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "weft_domain::cut_to::<16, _, _>"
    )]
    pub arch: Option<String>,
    /// The server's public address, which DNS points its apps' names at (decision 0050); absent from an agent
    /// that cannot tell.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub address: Option<core::net::IpAddr>,
    /// The id of the agent's data folder, made when the folder was: a server that loses its folder has a new one.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "weft_domain::cut_to::<64, _, _>"
    )]
    pub folder: Option<String>,
    /// Revisions routed to this server that it has no build for, to be built again here (decision 0036).
    #[serde(default, skip_serializing_if = "First::is_empty")]
    pub missing: First<MissingBuild, MOST_NAMED>,
    /// On a claim: how long the control plane may hold it while there is nothing to do (decision 0043), at most
    /// `MAX_HOLD_SECONDS`; absent, it is answered at once.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wait_seconds: Option<u64>,
    /// On a held claim: the `ETag` of the routing table the agent has, so a table that has moved since is
    /// answered at once.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub routes: Option<Name>,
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
    /// The edge address in the routing table the agent last wrote for its router (decision 0086): the router passes on
    /// every app of the team. Absent while that table has no part in the edge, and from an agent that does not say.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub edge_address: Option<core::net::IpAddr>,
    /// The release this server last went back from, and why: it would not start, or could not be fetched or
    /// checked. Said on every call until the server next takes a release.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub went_back: Option<WentBack>,
    /// On a claim: apps of this server stopped answering after it took the release it runs (decision 0069). It is told
    /// to go back from it, and its team's servers with it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub apps_silent: Option<AppsSilent>,
    /// How far each move its routing table gives it a part in has got (decision 0071), in claims and renewals alike.
    #[serde(default, skip_serializing_if = "First::is_empty")]
    pub moves: First<crate::MoveReport, MOST_NAMED>,
    /// The agent runs one-off commands (decision 0083): only such an agent is handed a run.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub runs: bool,
    /// The agent builds for other servers (decision 0094): only such an agent counts as a build server, or is
    /// handed a prebuild.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub builds_ahead: bool,
    /// The agent takes the build of a deployment with no commit, one made from a folder, from the team's bucket alone,
    /// and refuses the job where it cannot (decision 0096): only such an agent is handed one to build again. One from
    /// before would clone the branch in its place.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub takes_folders: bool,
    /// The agent runs a production as a spread of its home (decision 0178): only such a server is spread to, and only
    /// such a server's one app makes it busy enough to spread from.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub spreads: bool,
    /// The agent runs apps as plain processes (decision 0167): in no network of their own, so no private network
    /// reaches them. Absent from an agent that runs them in containers, and from one before private networks.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub plain_processes: bool,
    /// The public half of the key the server's router proves itself with to the team's other routers
    /// (`ed25519:<hex>`, decision 0167); absent from an agent before them, whose server no call from another reaches.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "weft_domain::cut_to::<128, _, _>"
    )]
    pub router_key: Option<String>,
    /// The release the server's router runs, as its last report says (decision 0115): a router that cannot move to its
    /// agent's release serves on by the one before. Absent while the router has not said.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub router_version: Option<SaidVersion>,
    /// Why the team's bucket does not answer this server (decision 0169): the last call of some kind (writing,
    /// reading, deleting, listing) failed, and none of that kind has been answered since. Absent while it answers.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bucket_away: Option<SaidReason>,
    /// On a claim: why the agent could not take the routing table it was just sent, which it cannot read. It asks
    /// only to be told of a release, which may be what reads the table: it is given no job.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub routes_unread: Option<SaidReason>,
    /// The agent holds each app to the memory its routes and its build job say (decision 0257). One that does not say so
    /// holds it to what every app of its environment gets.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub takes_memory: bool,
}

/// The most revisions without a build, or moves, one call names: more than the control plane acts on at once.
pub const MOST_NAMED: usize = 100;

/// A release a server tried and went back from, with why.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WentBack {
    pub version: SaidVersion,
    pub why: SaidReason,
    /// It ran, and went back because no claim of its was answered for five minutes: where the control plane was away
    /// meanwhile, that is held against nobody and the server is offered the release again. An agent from before this
    /// says it in words alone.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub unanswered: bool,
}

/// A release a server runs and that broke apps of its.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppsSilent {
    pub version: SaidVersion,
    /// The projects whose apps answered before the server took the release and no longer do; naming none says nothing.
    #[serde(default, skip_serializing_if = "First::is_empty")]
    pub projects: First<Name, MOST_NAMED>,
}

/// The longest a claim is held (decision 0043): a server counts as offline after a minute without one.
pub const MAX_HOLD_SECONDS: u64 = 20;

/// The header a switched control plane hands a server its key under the new secret key in, answering a call made
/// with its key under the old one (decision 0176). The agent keeps it and calls with it from then on.
pub const SERVER_KEY_HEADER: &str = "x-weft-server-key";

/// A revision a server is routed to and has no build for.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct MissingBuild {
    pub project: Name,
    pub revision: Name,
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
    pub server: Name,
    pub succeeded: bool,
    /// Why it failed, in a line a person can act on.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "weft_domain::cut_to::<8192, _, _>"
    )]
    pub detail: Option<String>,
    /// What the build's configuration asked for that Weft did not do, one line each.
    #[serde(default, skip_serializing_if = "First::is_empty")]
    pub warnings: First<OneLine<500>, MOST_NAMED>,
    /// The commit it built, once it had the code: a deploy of a branch learns which commit that was.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub commit: Option<Name>,
    /// The commit's whole message, once it had the code (decision 0199): kept on the revision when it has none yet.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub commit_message: Option<Text<8_192>>,
    /// What skipped it, when the project's own rules did (decision 0068). `succeeded` is false beside it, and
    /// `detail` says the same, so a control plane from before skipped deploys fails it rather than put a build
    /// that was never made live.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub skipped: Option<OneLine<500>>,
    /// What the build found it runs, when it succeeded (decision 0080).
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "crate::bounded::running")]
    pub running: Option<weft_domain::Running>,
    /// A run's exit code, when its command ran to its end (decision 0083); absent, `detail` says why it did not.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exit_code: Option<i32>,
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
    /// Send Weft's own lines, from this level (decision 0262). Absent, as on every server that is off: send none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lines_from: Option<crate::LinesFrom>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RouteEnvironment {
    Production,
    Preview,
    /// One this release does not know, from a newer control plane: no route of it is taken (the agent keeps the one it
    /// had for the host), and whatever meets one all the same asks who comes, as of a preview.
    #[serde(other)]
    Unknown,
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
    /// The app's home, where the asking server runs this production as a spread of it (decision 0178): run its web
    /// processes alone, since only the home runs its crons, workers, jobs and release command. Absent on the home,
    /// and for every app that does not spread.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spread_from: Option<String>,
    /// The app's other servers serving this production (decision 0178), the home first: a router whose own replicas
    /// of the routed revision are not up sends a visitor's request on, once, to one that runs it. Then those of its
    /// spreads starting or leaving, and the server it moves to, named running nothing: none is sent to, but the visitor
    /// each sends on is believed. A server the production moves to or off names its spreads alone, on a route it
    /// forwards too. Empty while the production runs on one server.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub servers: Vec<crate::RouteServer>,
    /// The addresses Weft has published this host at (decision 0210), for one of its own names that a names pass has
    /// published. Empty for any other: a custom domain, a private project's, a name not published yet or refused by the
    /// DNS provider, and every name of a control plane that publishes none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub published: Vec<core::net::IpAddr>,
    /// The megabytes set aside on the asking server for the app this route is of (decision 0257), read by
    /// `RoutingTable::memory_of`. Absent from a control plane that does not say: an app has what its environment gets.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "crate::agent_memory::said"
    )]
    pub memory_mb: Option<NonZeroU64>,
    /// Whether production's process answers here though the address is a preview's, as its branch's does (`AppName::runs_as`):
    /// `memory_mb` is production's then. Read by `RoutingTable::runs_as_production`.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub runs_as_production: bool,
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
    /// While the control plane's secret key changes (decision 0176), every public key it checks grants under, the one
    /// it signs with first: a grant signed under any of them is good. Empty while `key` is the only one.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub keys: Vec<String>,
    /// The team's servers forwarding requests here for apps that moved here, through their forwarding windows: the
    /// visitor a request names in `X-Forwarded-For` is believed from these addresses (decision 0071).
    /// Also the team's edge servers, each server that holds the edge address or may come to: they pass on every request
    /// for the team that reaches them (decision 0086).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub forwarders: Vec<core::net::IpAddr>,
    /// Who `forwarders` are, each by its id and its router's key: what a router believes a forwarded visitor by. Empty
    /// beside `forwarders` in a table from a control plane before it, whose router goes by their addresses.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub forwarding: Vec<crate::ForwardingServer>,
    /// The team's other servers this one forwards visitors to or takes them from (decision 0167): those among
    /// `forwarders`, those its moves forward to and those its edge passes to, each with its router's address and the
    /// key it proves itself with, where its agent said one. A visitor such a server forwards here is believed only
    /// over the channel between routers, and only signed with its key when an edge server passes a connection on; one
    /// it has no key for here (an agent from before keys) is believed by its address, as before.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub routers: Vec<crate::CallServer>,
    /// This server's part in its team's edge, while it may come to hold the edge address or the edge names it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub edge: Option<crate::EdgeRole>,
    /// Where the team's edge address is, for every server of the team; absent while the team has no edge, and from a
    /// control plane that does not say.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub edge_at: Option<crate::EdgeAt>,
    /// The wildcard this server's router proves by DNS-01 and serves every preview with (`*.<previews domain>`,
    /// decision 0101), while the control plane offers it to the server's team; absent, each preview gets a
    /// certificate of its own by HTTP-01.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wildcard: Option<String>,
    /// Addresses ACME HTTP-01 and visitors reach this router's hosts at (decision 0210): this server's public
    /// address and the team's edge address whenever edge mode is on (every server, not only holder/standby). Empty
    /// when the control plane does not know either yet; the router then only waits for any A/AAAA.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub addresses: Vec<core::net::IpAddr>,
    /// The routes of private projects (decision 0167): their apps run as any other, but answer only calls from the
    /// projects in their networks, never a visitor; kept apart from `routes`, which a router matches visitors on, so
    /// a router from before them never serves one.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub private: Vec<HostRoute>,
    /// The team's private networks and the apps in them, for calls between them; absent while it has none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub calls: Option<crate::Calls>,
    /// What each project routed here is called, by its id: what its agent's own lines in the project's logs call it.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub names: BTreeMap<String, String>,
    /// The team's stopped projects. None of them has a route here, so a router from before them never serves one.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub stopped: Vec<crate::StoppedProject>,
}

impl RoutingTable {
    /// Every app's route, visitors' and private projects' alike: what a server runs.
    pub fn every_route(&self) -> impl Iterator<Item = &HostRoute> {
        self.routes.iter().chain(&self.private)
    }
}

#[cfg(test)]
#[path = "agent_tests.rs"]
mod tests;
