//! What a scenario knows as it runs.

use std::sync::Arc;

use weft_adapter_fakes::MemoryStore;
use weft_agent::{Agent, Done};
use weft_domain::{AccessPolicy, AppState, DeploySpec, Resolution, RouterAction};
use weft_ports::ConfigError;
use weft_testkit::TempDir;

pub(crate) const TOKEN: &str = "features-token-features-token-0000";
pub(crate) const AGENT_TOKEN: &str = "features-agent-features-agent-0000";
/// The secret the scenario's GitHub signs webhook deliveries with.
pub(crate) const WEBHOOK_SECRET: &str = "features-webhook-secret";

/// What one `weft` command did.
#[derive(Debug, Clone)]
pub(crate) struct Outcome {
    pub(crate) code: i32,
    pub(crate) stdout: String,
    pub(crate) stderr: String,
}

#[derive(Debug, Default, cucumber::World)]
pub(crate) struct Weft {
    /// The control plane's address, once it is running.
    pub(crate) api: Option<String>,
    /// The control plane's state, for what servers report (builds finishing) until agents exist.
    pub(crate) control_plane: Option<Box<weft_control_plane::AppState<weft_control_plane::InMemory>>>,
    /// The control plane's HTTP server while it serves, and its port while it is down.
    pub(crate) serving: Option<crate::steps::down::Serving>,
    pub(crate) down: Option<crate::steps::down::Down>,
    /// The control plane's clock, so a scenario can let time pass.
    pub(crate) clock: Option<Arc<weft_adapter_fakes::ManualClock>>,
    /// The server's own key the control plane handed the scenario's agent, as its data folder keeps it.
    pub(crate) handed_key: Option<String>,
    pub(crate) last: Option<Outcome>,
    /// The pull requests GitHub holds, which the control plane comments on.
    pub(crate) pull_requests: Option<Arc<weft_adapter_fakes::FakePullRequests>>,
    /// A checkout on this machine, for `weft link` and `weft dev`.
    pub(crate) checkout: Option<TempDir>,
    /// The agent token a scenario made: its id and the token, which the agent's commands send.
    pub(crate) agent_token: Option<(String, String)>,
    /// Every command the scenario ran, with what it printed, for steps that need an earlier answer.
    pub(crate) history: Vec<(String, Outcome)>,
    /// The status and body of the last request a scenario's agent made through the router.
    pub(crate) answer: Option<(u16, String)>,
    /// What `weft mcp` answered, one message per line it wrote.
    pub(crate) answers: Vec<serde_json::Value>,
    /// The repository a config scenario reads.
    pub(crate) files: Vec<(String, String)>,
    pub(crate) config: Option<Box<Result<Option<DeploySpec>, ConfigError>>>,
    /// Files the build produced, for routing scenarios.
    pub(crate) built: Vec<String>,
    /// The project's variables, for routing scenarios whose routes fill them (decision 0154).
    pub(crate) variables: std::collections::BTreeMap<String, String>,
    pub(crate) resolution: Option<Resolution>,
    /// The repository a server will fetch: its name and files.
    pub(crate) repository: Option<(String, Vec<(String, String)>)>,
    /// What the connected server fetches from, for scenarios that push a new version.
    pub(crate) source: Option<weft_adapter_fakes::FixtureSource>,
    /// The repositories of a scenario whose projects each have their own, as GitHub holds them (decision 0167).
    pub(crate) repositories: Option<crate::steps::networked::Repositories>,
    /// Whether the servers connected next give their apps networks of their own (decision 0167).
    pub(crate) apps_have_networks: bool,
    pub(crate) agent: Option<Arc<Agent>>,
    /// The status and body the control plane answered GitHub's last delivery with.
    pub(crate) delivery: Option<(u16, String)>,
    /// The connected server's data directory, removed with the scenario, its router's loops stopped first.
    pub(crate) agent_data: Option<crate::steps::server_data::ServerData>,
    /// The ports of the apps the scenario killed, held so that no other scenario's app answers there.
    pub(crate) died: Vec<weft_testkit::ClosedPort>,
    /// The connected server's clock, which the scenario moves.
    pub(crate) server_clock: Option<Arc<weft_adapter_fakes::ManualClock>>,
    /// The GitHub people sign in with, when the control plane offers sign-in.
    pub(crate) github: Option<Arc<weft_adapter_fakes::FakeGitHub>>,
    /// Where the CLI keeps its token, for `weft login`.
    pub(crate) config_dir: Option<TempDir>,
    /// What `weft login` did.
    pub(crate) login: Option<Outcome>,
    /// The last page a scenario's browser ended on.
    pub(crate) page: Option<crate::browser::Page>,
    /// Where a scenario asked a sign-in to lead.
    pub(crate) next: Option<String>,
    /// The connected server's router, listening for real: `127.0.0.1:<port>`.
    pub(crate) router: Option<String>,
    /// That router's state: what it knows of each app, as it freezes and wakes them.
    pub(crate) router_state: Option<Arc<weft_router::RouterState>>,
    /// Where that router serves HTTPS, when it does, and the test authority its certificates come from.
    pub(crate) https: Option<std::net::SocketAddr>,
    /// The port every router that takes the channel from the team's others serves HTTPS on, held at each server's
    /// address until its router listens there.
    pub(crate) channel: Option<crate::steps::places::Places>,
    pub(crate) authority: Option<Arc<weft_adapter_fakes::TestCa>>,
    /// Whether the server's router asks for names a public authority would not issue for (decision 0101).
    pub(crate) any_name: bool,
    /// Whether the server's own resolver finds none of the names its router looks up, as one that asked before they were
    /// made and remembers that they were not there.
    pub(crate) finds_no_name: bool,
    /// The domain apps are named under, where a scenario needs one a public authority issues for: `weft.test` otherwise.
    pub(crate) platform: Option<String>,
    /// What the server's agent last answered a command sent over its socket.
    pub(crate) agent_answer: Option<weft_contracts::AgentAnswer>,
    /// A browser that keeps its cookies from one step to the next.
    pub(crate) browser: Option<crate::browser::Browser>,
    /// What the control plane holds back, set before it starts (decision 0088).
    pub(crate) abuse: weft_control_plane::config::AbuseSettings,
    /// The Vercel projects a scenario imports from.
    pub(crate) vercel: Option<Arc<weft_adapter_fakes::FakeHost>>,
    /// The token and name of the Vercel project a scenario set up.
    pub(crate) vercel_project: Option<(String, String)>,
    /// What the router answered a request for an image: status, content type and bytes.
    pub(crate) image: Option<(u16, String, Vec<u8>)>,
    /// The cloud account servers are created in, in memory.
    pub(crate) cloud: Option<Arc<weft_adapter_fakes::FakeCloud>>,
    /// The servers Weft reaches over SSH, in memory.
    pub(crate) ssh: Option<weft_adapter_fakes::FakeServers>,
    /// The connected server root runs `weft-ssh-keys-only` on.
    pub(crate) ssh_server: Option<weft_testkit::ssh_server::SshServer>,
    /// The server root runs `weft-ssh-guard` on, with its runtime service.
    pub(crate) ssh_guarded: Option<crate::steps::ssh_guard::GuardedServer>,
    /// The memory the scenario's real agent reports, when the scenario gives one.
    pub(crate) server_memory_mb: Option<u64>,
    /// The scenario's real agent has nothing to build a Dockerfile with, as a server without buildah.
    pub(crate) server_without_images: bool,
    /// The public address the connected server's agent is told it has (`WEFT_PUBLIC_ADDRESS`).
    pub(crate) server_address: Option<std::net::IpAddr>,
    /// The routing table a server last asked for.
    pub(crate) routing_table: Option<Box<weft_contracts::RoutingTable>>,
    /// How long the scenario's real agent waits between claims a control plane answers at once.
    pub(crate) server_poll: Option<std::time::Duration>,
    /// The scenario's real agent running on its own, as on a server, until the scenario ends.
    pub(crate) running: Option<crate::steps::held::Running>,
    /// Servers played through the agent API: id and memory.
    pub(crate) other_servers: Vec<(String, u64)>,
    /// Where the routers of those `edge.feature` plays answer the control plane (decision 0086).
    pub(crate) routers_answering: std::collections::BTreeSet<core::net::IpAddr>,
    /// Those of them whose requests for their routing table fail, while their other calls get through.
    pub(crate) without_a_table: std::collections::BTreeSet<String>,
    /// The processors those that say them have, for the autoscaler (decision 0093).
    pub(crate) processors: Vec<(String, u32)>,
    /// The kind of processor those that say one have (decision 0094).
    pub(crate) processor_kinds: Vec<(String, String)>,
    /// Those whose agent says it builds for other servers (decision 0094).
    pub(crate) build_servers: Vec<String>,
    /// DNS as the control plane's domain checks find it, and the certificates HTTPS answers with (decision 0098).
    pub(crate) resolver: Option<Arc<weft_adapter_fakes::MemoryResolver>>,
    pub(crate) certificates: Option<Arc<weft_adapter_fakes::MemoryCertificates>>,
    /// The control plane answering DNS for its domains, and its names loop, when a scenario has them.
    pub(crate) dns: Option<crate::steps::names::Answering>,
    /// The DNS provider that publishes Weft's names in its place, as passes the scenario makes leave it.
    pub(crate) dns_provider: Option<Box<weft_adapter_fakes::MemoryDns>>,
    /// What the last of them was given when it asked for work.
    pub(crate) claimed: Option<weft_contracts::Claimed>,
    /// The job each of them was last given.
    pub(crate) given: std::collections::BTreeMap<String, weft_contracts::AssignedJob>,
    /// The server the autoscaler added, by id.
    pub(crate) made_by_autoscaler: Option<String>,
    /// What the server's last turn did: `Some(None)` when there was nothing to do.
    pub(crate) done: Option<Option<Done>>,
    /// Its turn while the build it was given waits for the scenario.
    pub(crate) building: Option<tokio::task::JoinHandle<Option<Done>>>,
    /// The scenario's buckets, which the control plane opens (decision 0046), and the one it made last.
    pub(crate) buckets: Option<Arc<weft_adapter_fakes::FakeBuckets>>,
    pub(crate) bucket: Option<Arc<MemoryStore>>,
    /// The folder the scenario's commands run in (their `PWD`), when a step writes files there.
    pub(crate) folder: Option<weft_testkit::TempDir>,
    pub(crate) policy: Option<AccessPolicy>,
    pub(crate) app: Option<AppState>,
    pub(crate) action: Option<RouterAction>,
    /// Requests that keep arriving until a step ends them, and what each was answered.
    pub(crate) traffic: Vec<crate::steps::traffic::Traffic>,
    /// Weft's GitHub App in memory, and what its scenario keeps.
    pub(crate) github_app: Option<crate::steps::github_app::AppScenario>,
    /// The release the control plane names, when a scenario gives one (`WEFT_RELEASE_VERSION`).
    pub(crate) release: Option<String>,
    /// Servers played through the agent API as the rollout moves them, and what it told them.
    pub(crate) fleet: Option<crate::steps::agent_updates::Fleet>,
    /// The keys the servers a scenario plays call in with, as their agents keep them (decision 0176).
    pub(crate) secret_key: Option<Box<crate::steps::secret_key::Held>>,
    /// Where the scenario's releases are published, once its control plane names one.
    pub(crate) published: Option<crate::steps::taking::Published>,
    /// The Node releases and package managers the scenario publishes for its servers to fetch (decision 0090).
    pub(crate) runtimes: Option<std::sync::Arc<crate::steps::runtimes::Published>>,
    /// Real servers side by side, for apps moving between them.
    pub(crate) pool: Option<crate::steps::pool::Pool>,
    /// Each person's GitHub organisations as GitHub would list them now, by login, once a step names them.
    pub(crate) orgs: std::collections::BTreeMap<String, Vec<String>>,
    /// Where a pull request's comment showed its preview's screenshot: `<host>/_weft/screenshots/<token>.png`.
    pub(crate) screenshot: Option<String>,
    /// The link `weft --json logs shop --whole` gave (decision 0085).
    pub(crate) router_link: Option<String>,
    /// Stripe in memory, when the scenario's control plane bills through it (decision 0087), and what the control
    /// plane answered the last event sent to it.
    pub(crate) stripe: Option<Arc<weft_adapter_fakes::FakeStripe>>,
    pub(crate) stripe_answer: Option<u16>,
    /// The line for the control plane's log after it checked which events Stripe sends.
    pub(crate) stripe_said: Option<String>,
    /// The team's billing lock, while a scenario has another change to its plan under way.
    pub(crate) plan_changing: Option<weft_adapter_fakes::HeldBilling>,
    /// The member's referral code from `weft referrals` (decision 0198).
    pub(crate) referral_code: Option<String>,
    /// The team attributed under that code in this scenario.
    pub(crate) referred_team: Option<weft_domain::TeamId>,
    /// Google's Web Risk in memory, which the control plane's reputation check asks (decision 0089), when each
    /// project was last asked about, and what `/report` answered the last report sent to it.
    pub(crate) reputation: Option<Arc<weft_adapter_fakes::FakeReputation>>,
    pub(crate) reputation_checked: std::collections::BTreeMap<weft_domain::ProjectId, weft_domain::Timestamp>,
    pub(crate) report_answer: Option<(u16, String)>,
    /// The mail the control plane sent, when it mails alerts (decision 0100), and the page a link in one opened.
    pub(crate) mail: Option<crate::steps::alerts::Mailbox>,
    /// The scenario's MCP client, signing in to the control plane with OAuth (decision 0161).
    pub(crate) mcp: Option<Box<crate::steps::mcp_http::McpClient>>,
    /// How full the connected server's disk is, as its agent reads it (decision 0185).
    pub(crate) disk: crate::steps::disk_floor::Disk,
    /// What the kernel counted of the connected server's apps going over their memory.
    pub(crate) memory: crate::steps::over_memory::Memory,
    /// The PostHog the control plane sends its errors to, and a request that failed with the lines written for it.
    pub(crate) errors: crate::steps::errors::Errors,
    /// What the last answer said of its times in whole numbers: in all, at the database, and its statements.
    pub(crate) answer_times: Option<[u64; 3]>,
}

impl Drop for Weft {
    /// The connected server's own loop stops before its folder goes. Fields drop in the order they are written,
    /// and the folder comes first, so the agent took turns in it after it went and made it again.
    fn drop(&mut self) {
        self.running = None;
    }
}

impl Weft {
    pub(crate) fn last(&self) -> &Outcome {
        self.last.as_ref().expect("no command has run in this scenario")
    }

    pub(crate) fn spec(&self) -> &DeploySpec {
        match self.config.as_deref() {
            Some(Ok(Some(spec))) => spec,
            other => panic!("no deploy configuration was read: {other:?}"),
        }
    }
}
