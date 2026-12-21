//! The command line, as clap parses it. Every operation in `weft_contracts::OPERATIONS` has a command here;
//! `tests::has_a_command_for_every_operation` fails otherwise.

use clap::{Parser, Subcommand};

pub use crate::args_blobs::BlobsCommand;
pub use crate::args_deployments::{DeployArgs, DeploymentsCommand, UploadsCommand};
pub use crate::args_firewall::FirewallCommand;
pub use crate::args_jobs::JobsCommand;
pub use crate::args_networks::NetworksCommand;
pub use crate::args_project::{BypassCommand, DomainsCommand, EnvCommand};
pub use crate::args_servers::{
    AgentsCommand, CloudsCommand, EdgeArgs, EdgeCommand, ServersCommand, StorageCommand,
};
pub(crate) use crate::runs::RunsCommand;
pub use crate::tokens::TokensCommand;

#[derive(Parser)]
#[command(name = "weft", version = weft_contracts::VERSION, about = "Weft Deploy: Vercel simplicity on your own servers")]
pub struct Cli {
    /// Print machine-readable JSON instead of text (errors too, on stdout).
    #[arg(long, global = true)]
    pub json: bool,

    /// The control plane's URL [env: WEFT_API_URL] [default: http://127.0.0.1:4700]
    #[arg(long, global = true)]
    pub api: Option<String>,

    /// The API token [env: WEFT_TOKEN]
    #[arg(long, global = true)]
    pub token: Option<String>,

    /// Send a write with this idempotency key: the same command run again with the same key happens once,
    /// and answers as it did the first time
    #[arg(long, global = true)]
    pub idempotency_key: Option<String>,

    #[command(subcommand)]
    pub command: Command,
}

/// Everything but the token, which a `{:?}` in a log or an error must never print.
impl std::fmt::Debug for Cli {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Cli")
            .field("json", &self.json)
            .field("api", &self.api)
            .field("idempotency_key", &self.idempotency_key)
            .field("command", &self.command)
            .finish_non_exhaustive()
    }
}

#[derive(Debug, Subcommand)]
pub enum Command {
    /// Create, list and inspect projects
    #[command(subcommand)]
    Projects(ProjectsCommand),
    /// Deploy a branch of a project, or a folder on this machine; production's branch goes live when its build is ready
    Deploy(DeployArgs),
    /// List a project's deployments
    #[command(subcommand)]
    Deployments(DeploymentsCommand),
    /// Point production at a ready deployment, without rebuilding
    Promote {
        /// The project's name
        project: String,
        /// The deployment's id, from `weft deployments list`
        deployment: String,
    },
    /// Move production back to the deployment it served before, without rebuilding
    Rollback {
        /// The project's name [default: the one `weft link` linked this folder to]
        project: Option<String>,
    },
    /// Make a link that opens a branch's preview for someone without GitHub, until it runs out
    Share {
        /// The project's name
        project: String,
        /// The branch whose preview it opens [default: the project's production branch]
        #[arg(long)]
        branch: Option<String>,
        /// How many days it lasts, up to 30 [default: 7]
        #[arg(long)]
        days: Option<String>,
    },
    /// The share links a project's team made that have not run out, and one revoked alone
    ShareLinks(crate::share_links::ShareLinksArgs),
    /// How a project's production key (WEFT_TOKEN) stands, and the key rotated alone when it leaked
    AppKey(crate::app_key::AppKeyArgs),
    /// Read what a project's processes printed, every process in one stream, with secrets redacted
    Logs {
        /// The project's name [default: the one `weft link` linked this folder to]
        project: Option<String>,
        /// How many of the newest lines to show (at most 1000)
        #[arg(long, default_value_t = 100)]
        lines: usize,
        /// Only lines after this one (a `seq`, from `--json`)
        #[arg(long)]
        after: Option<u64>,
        /// Keep printing new lines as they arrive, until interrupted
        #[arg(long, short)]
        follow: bool,
        /// Every line its servers keep (14 days), read from each server and merged by time; with --json, the links
        #[arg(long, conflicts_with_all = ["lines", "after", "follow"])]
        whole: bool,
    },
    /// Read what a project's apps did by the minute: requests, latency, bytes sent, CPU and memory
    Metrics {
        /// The project's name [default: the one `weft link` linked this folder to]
        project: Option<String>,
        /// Only this deployment's minutes (its id, from `weft deployments list`)
        #[arg(long)]
        deployment: Option<String>,
        /// How many minutes back, the one in progress included (at most 1440, a day; with --full, 20160, two weeks)
        #[arg(long, default_value_t = 60)]
        minutes: u64,
        /// What its servers keep (two weeks), read from each and added up: the busiest routes and the slowest requests
        #[arg(long, conflicts_with = "deployment")]
        full: bool,
    },
    /// Say whether a project's production is up and since when, its outages and its newest checks
    Uptime {
        /// The project's name [default: the one `weft link` linked this folder to]
        project: Option<String>,
    },
    /// Make, list and revoke tokens that open a project's protected previews from CI and agents
    #[command(subcommand)]
    Bypass(BypassCommand),
    /// Add, list and remove a project's custom domains
    #[command(subcommand)]
    Domains(DomainsCommand),
    /// Set, list, remove and pull a project's environment variables
    #[command(subcommand)]
    Env(EnvCommand),
    /// List the servers whose agents have connected
    #[command(subcommand)]
    Servers(ServersCommand),
    /// The operator's: move every server's agent to the control plane's release in stages, or halt it
    #[command(subcommand)]
    Agents(AgentsCommand),
    /// The operator's: where a change of the control plane's secret key stands, and when the key before may go
    SecretKey(crate::secret_key::SecretKeyArgs),
    /// The operator's: reports of abuse from anyone, and taking a project down or putting it back
    Abuse(crate::abuse::AbuseArgs),
    /// Serve every operation as an MCP tool over stdin and stdout, for coding agents
    Mcp,
    /// Link this folder to a project, so commands here may leave it out; unnamed, the one of its GitHub remote
    Link {
        /// The project's name
        project: Option<String>,
    },
    /// Run the app here with the project's preview variables, at a local URL named like its preview
    Dev {
        /// The project's name [default: the one `weft link` linked this folder to]
        project: Option<String>,
    },
    /// Print every command and MCP tool as Markdown: what each does, its route, inputs and the token it needs
    Reference,
    /// Sign in with GitHub in the browser, and keep a token of your own for this control plane
    Login {
        /// Print the sign-in address without opening a browser
        #[arg(long)]
        no_browser: bool,
    },
    /// Forget the token `weft login` kept for this control plane
    Logout,
    /// Say who the API takes you to be: a member's GitHub login, the operator's token, or an agent token
    Whoami,
    /// Add, list and remove the team's members, by GitHub login
    #[command(subcommand)]
    Members(MembersCommand),
    /// Make, list and revoke tokens for agents: one project, its previews or production too, for some days
    #[command(subcommand)]
    Tokens(TokensCommand),
    /// Who may open a project's previews, and whether production asks for sign-in too
    #[command(subcommand)]
    Access(AccessCommand),
    /// The addresses a project refuses or lets in alone, and how many requests each may send
    #[command(subcommand)]
    Firewall(FirewallCommand),
    /// The team's private networks: the projects one holds reach each other at http://<project>.internal
    #[command(subcommand)]
    Networks(NetworksCommand),
    /// Queue and list a project's background jobs, POSTed to its production app once due
    #[command(subcommand)]
    Jobs(JobsCommand),
    /// Run a shell command once against a deployment (a migration, a seed script), on the server that runs its
    /// app, in a copy of its build with its variables: prints what it prints, and exits with its exit code
    Run {
        /// The project's name
        project: String,
        /// The command, quoted as one argument, as `sh -c` takes it
        command: String,
        /// The deployment to run it against (its id, from `weft deployments list`) [default: production's]
        #[arg(long)]
        deployment: Option<String>,
        /// Start it and say which run it is, without waiting for it to end
        #[arg(long)]
        detach: bool,
    },
    /// Read a run started with `weft run`
    #[command(subcommand)]
    Runs(RunsCommand),
    /// Put, fetch, list and remove a project's files, kept in the team's own bucket and moved by signed URLs
    #[command(subcommand)]
    Blobs(BlobsCommand),
    /// Send a folder's packed archive to deploy it yourself; `weft deploy --folder` does it all in one command
    #[command(subcommand)]
    Uploads(UploadsCommand),
    /// Connect DigitalOcean, Hetzner or Vultr accounts so Weft can create servers in them
    #[command(subcommand)]
    Clouds(CloudsCommand),
    /// The team's own S3 bucket: where builds and snapshots are kept, so an app moves between servers
    #[command(subcommand)]
    Storage(StorageCommand),
    /// One permanent address for every app of the team in a connected cloud, with automatic failover standby once a second server joins
    Edge(EdgeArgs),
    /// The team's plan on a hosted control plane: where it stands, a link to pay, and Stripe's portal
    Billing(crate::billing::BillingArgs),
    /// What the platform did on its own, or would have done, and why: every autoscaling action
    Activity,
    /// The addresses the team's alerts are mailed to: a server offline or back, production down or back up
    Alerts(crate::alerts::AlertsArgs),
    /// Weft's GitHub App: the repositories it reads for the team, private ones included
    #[command(subcommand)]
    Github(GithubCommand),
    /// Move a project here from another host
    #[command(subcommand)]
    Import(ImportCommand),
}

#[derive(Debug, Subcommand)]
pub enum GithubCommand {
    /// List the repositories Weft's GitHub App reads for the team, and where to install it on more
    Repos,
}

#[derive(Debug, Subcommand)]
pub enum ImportCommand {
    /// Copy a Vercel project's repository, root directory, variables and domains. The Vercel token comes
    /// from VERCEL_TOKEN, or is read from the input: never from the command line
    Vercel {
        /// The Vercel project's name or id
        vercel_project: String,
        /// The Vercel team the project is under, if any
        #[arg(long)]
        team: Option<String>,
        /// The Weft project to make or add to [default: Vercel's name]
        #[arg(long)]
        name: Option<String>,
    },
}

#[derive(Debug, Subcommand)]
pub enum MembersCommand {
    /// Add someone to the team: they can sign in with GitHub, use the API and open previews
    Add {
        /// Their GitHub login
        login: String,
    },
    /// List the team's members
    List,
    /// Remove someone from the team: their tokens and sessions stop on their next request
    Remove {
        /// Their GitHub login
        login: String,
    },
}

#[derive(Debug, Subcommand)]
pub enum AccessCommand {
    /// Show who may open a project's previews, and whether production asks for sign-in too
    Show {
        /// The project's name
        project: String,
    },
    /// Let someone into a project's previews: team members, a GitHub org, team or user, or share links
    Allow {
        /// The project's name
        project: String,
        /// Who: team-members, org:<org>, team:<org>/<team>, user:<login> or share-links
        who: String,
    },
    /// Stop letting someone in; whoever is signed in is checked on their next request
    Deny {
        /// The project's name
        project: String,
        /// Who: team-members, org:<org>, team:<org>/<team>, user:<login> or share-links
        who: String,
    },
    /// Ask for sign-in on production too (on), or leave it public (off)
    ProtectProduction {
        /// The project's name
        project: String,
        /// on or off
        protect: String,
    },
    /// Give a project no public address (on): only its networks reach it. Or give it back (off)
    Private {
        /// The project's name
        project: String,
        /// on or off
        private: String,
    },
}

#[derive(Debug, Subcommand)]
pub enum ProjectsCommand {
    /// Create a project that deploys a GitHub repository
    Create {
        /// The project's name: lowercase letters, digits and single hyphens
        name: String,
        /// The repository, as owner/name
        #[arg(long)]
        repo: String,
        /// Where in the repository the project lives, such as web/site [default: the repository's root]
        #[arg(long)]
        root_directory: Option<String>,
        /// The branch whose deploys go to production; every other branch deploys a preview [default: the
        /// repository's default branch, when Weft's GitHub App reads it, else main]
        #[arg(long)]
        production_branch: Option<String>,
        /// Relative Dockerfile path inside the project (such as ci_cd/Dockerfile), or `none` to skip root
        /// Dockerfile detection and use native framework detection
        #[arg(long = "dockerfile", alias = "dockerfile-path")]
        dockerfile_path: Option<String>,
        /// Node version for builds; wins over repo pins
        #[arg(long = "node-version")]
        node_version: Option<String>,
    },
    /// Change a project's settings: where it lives, its production branch and its build settings apply from its next
    /// deploy, when it freezes at once
    Update {
        /// The project's name
        name: String,
        /// Where in the repository the project lives, such as web/site; "" for the repository's root
        #[arg(long)]
        root_directory: Option<String>,
        /// The branch whose deploys go to production from its next deploy
        #[arg(long)]
        production_branch: Option<String>,
        /// When its previews freeze once nobody opens them: idle minutes (1 to 10080), never, or default
        #[arg(long)]
        freeze_previews: Option<String>,
        /// When production freezes once nobody opens it: idle minutes (1 to 10080), never, or default (never)
        #[arg(long)]
        freeze_production: Option<String>,
        /// The project's own install command, used where the repository's vercel.json sets none; "" clears it
        #[arg(long)]
        install_command: Option<String>,
        /// The project's own build command, used where the repository's vercel.json sets none; "" clears it
        #[arg(long)]
        build_command: Option<String>,
        /// The project's own output directory, inside the project's, used where the repository's vercel.json sets
        /// none; "" clears it
        #[arg(long)]
        output_directory: Option<String>,
        /// The project's own development command for weft dev, used where the repository's vercel.json sets none;
        /// "" clears it
        #[arg(long)]
        dev_command: Option<String>,
        /// Relative Dockerfile path inside the project (such as ci_cd/Dockerfile), or `none` to skip root
        /// Dockerfile detection and use native framework detection; "" clears it
        #[arg(long = "dockerfile", alias = "dockerfile-path")]
        dockerfile_path: Option<String>,
        /// Node version for builds; `auto` or "" clears to auto-detect (repo pin, else Node 22 LTS)
        #[arg(long = "node-version")]
        node_version: Option<String>,
    },
    /// List the team's projects
    List,
    /// Show one project and its URL
    Get {
        /// The project's name
        name: String,
    },
    /// Delete a project: its deployments, variables, domains and the rest go with it, its apps stop, and its servers
    /// get their memory back. This cannot be undone
    Delete {
        /// The project's name
        name: String,
    },
}

/// The command an operation's CLI words name in `root`: subcommands, then a switch on the last of them when the
/// words end in one (`["logs", "--whole"]`).
pub fn command_for<'a>(root: &'a clap::Command, words: &[&str]) -> Option<&'a clap::Command> {
    words.iter().try_fold(root, |command, word| match word.strip_prefix("--") {
        Some(long) => command
            .get_arguments()
            .any(|a| a.get_long() == Some(long) && matches!(a.get_action(), clap::ArgAction::SetTrue))
            .then_some(command),
        None => command.find_subcommand(word),
    })
}

#[cfg(test)]
#[path = "args_tests.rs"]
mod tests;
