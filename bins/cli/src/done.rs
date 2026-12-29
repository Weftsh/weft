//! What a command produced, for `output` to print.

use weft_contracts::{
    BypassCreated, BypassList, BypassRevoked, DeployPlan, DeploymentView, DomainList, DomainRemoved,
    DomainView, EnvChanged, EnvCopied, EnvExported, EnvList, EnvValues, ImportReport, InstallScript, LogView,
    MemberAdded, MemberList, MemberRemoved, MetricsView, ProjectView, ServerConnected, ServerInstalled,
    ServerView, TokenCreated, TokenRevoked, TokenView, UptimeView, WhoAmI,
};

/// Who `weft login` signed in, where their token is kept, and when it stops and after how many days, as the control
/// plane says: absent from one before decision 0066, whose tokens last while their person is a member.
#[derive(Debug)]
pub(crate) struct LoggedIn {
    pub login: String,
    pub kept_in: String,
    pub expires_at: Option<u64>,
    pub days: Option<u64>,
}

/// What a command produced, for `output` to print.
#[derive(Debug)]
pub(crate) enum Done {
    Created(ProjectView),
    Project(ProjectView),
    Projects(Vec<ProjectView>),
    /// A project deleted, and the custom domains that pointed at it.
    ProjectDeleted(weft_contracts::ProjectDeleted),
    /// A project after `projects stop` or `projects start`, and which it was.
    Stop(ProjectView, Stop),
    /// A project changed, and which of its settings were asked to: they apply at different times.
    Updated(ProjectView, Changed),
    Deploying(String, DeploymentView),
    /// A deploy from a folder, or `weft uploads create` (decision 0096).
    Folder(crate::deploy::FolderDone),
    /// The project this folder is linked to, and where the link is kept.
    Linked(String, String),
    /// What a deploy would do: a dry run.
    DeployPlan(String, DeployPlan),
    /// A project's deployments, with what is needed to say that one went over its memory.
    Deployments(crate::over_memory::ListOf, Vec<DeploymentView>),
    Live(String, DeploymentView),
    PreviewRemoved(weft_contracts::PreviewRemoved),
    /// The servers, and the time now (milliseconds since the epoch) for "last seen".
    Servers(Vec<ServerView>, u64),
    EnvList(String, EnvList),
    EnvChanged(String, EnvChanged),
    EnvValues(String, EnvValues),
    EnvCopied(String, EnvCopied),
    /// One-time export key and decrypt command — never the ciphertext blob.
    EnvExported(String, EnvExported),
    Logs(String, LogView),
    /// A deployment's build output, by its id.
    BuildLog(String, LogView),
    /// A project's minutes, and how many minutes back were asked for.
    Metrics(String, u64, MetricsView),
    /// A project's uptime, and the time now (milliseconds since the epoch) for "ago".
    Uptime(String, u64, UptimeView),
    DomainAdded(String, DomainView),
    Domains(String, DomainList),
    DomainRemoved(String, DomainRemoved),
    BypassCreated(String, BypassCreated),
    BypassList(String, BypassList),
    BypassRevoked(String, BypassRevoked),
    LoggedIn(LoggedIn),
    /// Whether there was a token to forget.
    LoggedOut(bool),
    /// Who the API takes the token to be, and the time now for an agent token's last day.
    WhoAmI(WhoAmI, u64),
    /// A token for an agent, shown this once, and the time now.
    TokenCreated(TokenCreated, u64),
    Tokens(Vec<TokenView>, u64),
    TokenRevoked(TokenRevoked),
    MemberAdded(MemberAdded),
    Members(MemberList),
    MemberRemoved(MemberRemoved),
    /// And what production serves, by which the words say how to deploy it.
    Imported(Box<ImportReport>, crate::deploy_words::Production),
    /// And whether it was asked that Weft keep its key to it.
    ServerConnected(ServerConnected, bool),
    InstallScript(InstallScript),
    Installed(ServerInstalled),
    Access(weft_contracts::AccessView),
    /// A project's firewall, and what the change that answered with it did, in words.
    Firewall(weft_contracts::FirewallView, Option<String>),
    /// What `weft networks` did.
    Networks(crate::networks::NetworksDone),
    /// What `weft marketplace` did.
    Marketplace(crate::marketplace::MarketplaceDone),
    /// What `weft jobs` did, and when it was asked.
    Jobs(crate::jobs::JobsDone, u64),
    /// What `weft blobs` did, and when it was asked.
    Blobs(crate::blobs::BlobsDone, u64),
    /// A share link, and the project it opens.
    Shared(String, weft_contracts::ShareLinkView),
    CloudConnected(weft_contracts::CloudView),
    Clouds(Vec<weft_contracts::CloudView>),
    CloudDisconnected(weft_contracts::CloudDisconnected),
    CloudServerCreated(weft_contracts::CloudServerCreated),
    CloudServerDestroyed(weft_contracts::CloudServerDestroyed),
    ServerRemoved(weft_contracts::ServerRemoved),
    ServerDrained(weft_contracts::ServerDrained),
    ServerUndrained(weft_contracts::ServerUndrained),
    /// Whether Weft's own lines are sent from a server, after `servers weft-logs`.
    WeftLogs(weft_contracts::ServerWeftLogs),
    /// A server's SSH key rotated or revoked.
    SshKey(crate::servers::KeyDone),
    /// What Weft knows of a server, for support (`servers diagnose`).
    Diagnosis(Box<weft_contracts::ServerDiagnosis>),
    /// An account after `clouds scaling` or `clouds limit`, and which it was.
    CloudChanged(weft_contracts::CloudView, crate::clouds::Changed),
    /// The sizes a provider offers in a region.
    CloudSizes(weft_contracts::SizesView),
    Activity(Vec<weft_contracts::ActivityView>),
    Edge(crate::edge::EdgeDone),
    Abuse(crate::abuse::AbuseDone),
    Billing(crate::billing::BillingDone),
    Referrals(crate::referrals::ReferralsDone),
    Alerts(crate::alerts::AlertsDone),
    Webhooks(crate::webhooks::WebhooksDone),
    ShareLinks(crate::share_links::ShareLinksDone),
    AppKey(crate::app_key::AppKeyDone),
    GitHubRepos(weft_contracts::GitHubRepositories),
    /// The team's bucket after `storage connect`, `show` or `disconnect`, and which it was.
    Storage(crate::storage::Said, weft_contracts::StorageStatus),
    /// The policy a bucket's key needs (`storage policy`).
    StoragePolicy(weft_contracts::StoragePolicy),
    /// The agent rollout after `agents rollout` or `agents halt`, and when it was asked, in seconds.
    Rollout(weft_contracts::RolloutView, u64),
    /// Where a change of the secret key stands (`secret-key status`).
    SecretKey(weft_contracts::SecretKeyView),
}

/// What was asked of a project that runs or is stopped.
#[derive(Debug, Clone, Copy)]
pub(crate) enum Stop {
    Stopped,
    Started,
    /// It was to start, and was not stopped.
    Ran,
}

/// Which of a project's settings a `projects update` asked to change.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Changed {
    /// Where it lives, its production branch, or its memory: from its next deploy.
    pub next_deploy: bool,
    /// When it freezes: at once.
    pub freeze: bool,
    /// Whether branch previews deploy: at once.
    pub branch_previews: bool,
}
