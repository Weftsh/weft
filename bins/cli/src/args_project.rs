//! A project's command line: `weft projects`, plus bypass tokens, custom domains and variables
//! (`weft bypass`, `weft domains`, `weft env`).

use clap::{Args, Subcommand};

/// A variable's value given as an argument: a secret, so the command prints without it.
#[derive(Clone, PartialEq, Eq)]
pub struct TypedValue(pub String);

impl std::str::FromStr for TypedValue {
    type Err = std::convert::Infallible;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        Ok(Self(value.to_owned()))
    }
}

impl std::fmt::Debug for TypedValue {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("(not shown)")
    }
}

#[derive(Debug, Subcommand)]
pub enum BypassCommand {
    /// Make a token that opens the project's previews; it is shown this once
    Create {
        /// The project's name
        project: String,
        /// previews, or previews-and-production [default: previews]
        #[arg(long)]
        scope: Option<String>,
    },
    /// List the project's tokens: their ids and scopes, never the tokens
    List {
        /// The project's name
        project: String,
    },
    /// Revoke a token; routers refuse it from their next refresh
    Revoke {
        /// The project's name
        project: String,
        /// The token's id, from `weft bypass list`
        id: String,
    },
}

#[derive(Debug, Subcommand)]
pub enum DomainsCommand {
    /// Add a custom domain: production answers on it once its DNS points at the server
    Add {
        /// The project's name
        project: String,
        /// The domain, such as www.example.com
        domain: String,
    },
    /// List a project's custom domains
    List {
        /// The project's name
        project: String,
    },
    /// Remove a custom domain; it stops answering
    Remove {
        /// The project's name
        project: String,
        /// The domain to remove
        domain: String,
    },
}

#[derive(Debug, Subcommand)]
pub enum EnvCommand {
    /// List a project's variables and the environments each is set for, never their values
    List {
        /// The project's name [default: the one `weft link` linked this folder to]
        project: Option<String>,
    },
    /// Set a variable for production, previews or both, and deploy again what each runs so it takes the value
    Set {
        /// The project's name
        project: String,
        /// The variable's name, such as DATABASE_URL
        key: String,
        /// The value; read from standard input when left out, so it stays out of shell history. Empty (`""`), each
        /// environment named keeps the one it has. It may start with a dash; one that is a flag of this command goes
        /// after `--`
        #[arg(allow_hyphen_values = true)]
        value: Option<TypedValue>,
        /// production, preview, or both comma-separated [default: both]
        #[arg(long)]
        environment: Option<String>,
        /// Take the value away from every environment not named
        #[arg(long)]
        only: bool,
        /// Say what would change, and change nothing
        #[arg(long)]
        dry_run: bool,
        /// Set the variable only: what runs keeps its values until its next deploy
        #[arg(long)]
        no_redeploy: bool,
    },
    /// Remove a variable from every environment, and deploy again what each runs so it goes without it
    Unset {
        /// The project's name
        project: String,
        /// The variable's name
        key: String,
        /// Say whether anything would be removed, and remove nothing
        #[arg(long)]
        dry_run: bool,
        /// Remove the variable only: what runs keeps it until its next deploy
        #[arg(long)]
        no_redeploy: bool,
    },
    /// Print every variable's value in one environment, as a .env file
    Pull {
        /// The project's name [default: the one `weft link` linked this folder to]
        project: Option<String>,
        /// production or preview
        #[arg(long, default_value = "production")]
        environment: String,
    },
    /// Copy variables from another project on the same team (never prints values)
    #[command(name = "copy-from")]
    CopyFrom {
        /// The target project's name
        project: String,
        /// The source project's name on this team
        #[arg(long)]
        from: String,
        /// production or preview: which environment to copy
        #[arg(long)]
        environment: String,
        /// Names to copy, comma-separated; absent means every variable in that environment
        #[arg(long)]
        keys: Option<String>,
        /// Replace names the target already has
        #[arg(long)]
        overwrite: bool,
        /// Say which names would be copied, overwritten or skipped, and change nothing
        #[arg(long)]
        dry_run: bool,
        /// Copy only: what runs keeps its values until its next deploy
        #[arg(long)]
        no_redeploy: bool,
    },
    /// Email an encrypted .env for one environment; print the one-time key (never the blob)
    Export {
        /// The project's name
        project: String,
        /// production or preview
        #[arg(long)]
        environment: String,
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
    /// Change a project's settings (root, branch, build, freeze, memory, branch previews, auto-deploy, worker-only, uptime mail)
    Update(Box<ProjectUpdate>),
    /// List the team's projects
    List,
    /// Show one project and its URL
    Get {
        /// The project's name
        name: String,
    },
    /// Stop a project: its production, previews, workers, crons and background jobs, until it is started again. Its
    /// variables, domains and deployments stay, and a push does not start it
    Stop {
        /// The project's name
        name: String,
    },
    /// Start a stopped project again as it was: nothing is built
    Start {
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

/// Fields of `weft projects update` (boxed so `ProjectsCommand` stays small).
#[derive(Debug, Args)]
pub struct ProjectUpdate {
    /// The project's name
    pub name: String,
    /// Where in the repository the project lives, such as web/site; "" for the repository's root
    #[arg(long)]
    pub root_directory: Option<String>,
    /// The branch whose deploys go to production from its next deploy
    #[arg(long)]
    pub production_branch: Option<String>,
    /// When its previews freeze once nobody opens them: idle minutes (1 to 10080), never, or default
    #[arg(long)]
    pub freeze_previews: Option<String>,
    /// When production freezes once nobody opens it: idle minutes (1 to 10080), never, or default (never)
    #[arg(long)]
    pub freeze_production: Option<String>,
    /// How much memory each running instance of production gets, from its next deploy: whole megabytes (128 to 65536),
    /// or default (512). Next.js needs 256 or more
    #[arg(long, value_name = "MB|default")]
    pub memory_production: Option<String>,
    /// How much memory each running instance of a preview gets, from its next deploy: whole megabytes (128 to 65536),
    /// or default (256). Next.js needs 256 or more
    #[arg(long, value_name = "MB|default")]
    pub memory_previews: Option<String>,
    /// The project's own install command, used where the repository's vercel.json sets none; "" clears it
    #[arg(long)]
    pub install_command: Option<String>,
    /// The project's own build command, used where the repository's vercel.json sets none; "" clears it
    #[arg(long)]
    pub build_command: Option<String>,
    /// The project's own output directory, inside the project's, used where vercel.json sets none; "" clears it
    #[arg(long)]
    pub output_directory: Option<String>,
    /// The project's own development command for weft dev, used where vercel.json sets none; "" clears it
    #[arg(long)]
    pub dev_command: Option<String>,
    /// Relative Dockerfile path, or `none` to skip root Dockerfile detection; "" clears it
    #[arg(long = "dockerfile", alias = "dockerfile-path")]
    pub dockerfile_path: Option<String>,
    /// Node version for builds; `auto` or "" clears to auto-detect (repo pin, else Node 22 LTS)
    #[arg(long = "node-version")]
    pub node_version: Option<String>,
    /// Whether non-production branches create preview deployments: on or off
    #[arg(long = "branch-previews", value_name = "on|off")]
    pub branch_previews_enabled: Option<String>,
    /// Whether GitHub pushes create deployments: on or off (manual deploys still work when off)
    #[arg(long = "auto-deploy", value_name = "on|off")]
    pub auto_deploy: Option<String>,
    /// Whether a Dockerfile project runs as a background worker with no HTTP PORT: on or off
    #[arg(long = "worker-only", value_name = "on|off")]
    pub worker_only: Option<String>,
    /// Whether production down/up is mailed: on or off
    #[arg(long = "uptime-alerts", value_name = "on|off")]
    pub uptime_alerts_enabled: Option<String>,
    /// Whether recovery (back up) mails are sent: on or off
    #[arg(long = "uptime-recovery-alerts", value_name = "on|off")]
    pub uptime_recovery_alerts: Option<String>,
    /// Continuous downtime before a production-down mail, in seconds; `default` clears the override
    #[arg(long = "downtime-alert-delay", value_name = "SECONDS|default")]
    pub downtime_alert_delay_seconds: Option<String>,
    /// Whether deploys pause uptime mail: on, off, or default (inherit the team)
    #[arg(long = "pause-alerts-during-deploy", value_name = "on|off|default")]
    pub pause_alerts_during_deploy: Option<String>,
}
