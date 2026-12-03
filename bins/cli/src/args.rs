//! The command line, as clap parses it. Every operation in `weft_contracts::OPERATIONS` has a command here;
//! `tests::has_a_command_for_every_operation` fails otherwise.

use clap::{Parser, Subcommand};

pub use crate::args_deployments::DeploymentsCommand;
pub use crate::args_servers::{CloudsCommand, ServersCommand, StorageCommand};
pub use crate::tokens::TokensCommand;

#[derive(Debug, Parser)]
#[command(name = "weft", version, about = "Weft Deploy: Vercel simplicity on your own servers")]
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

#[derive(Debug, Subcommand)]
pub enum Command {
    /// Create, list and inspect projects
    #[command(subcommand)]
    Projects(ProjectsCommand),
    /// Deploy a branch of a project; production's branch goes live when its build is ready
    Deploy {
        /// The project's name [default: the one `weft link` linked this folder to]
        project: Option<String>,
        /// The branch to deploy [default: the production branch]
        #[arg(long)]
        branch: Option<String>,
        /// The commit to deploy, by its full id [default: the branch's latest]
        #[arg(long)]
        commit: Option<String>,
        /// Say what the deploy would do, and deploy nothing
        #[arg(long)]
        dry_run: bool,
    },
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
        /// The branch whose preview it opens [default: main]
        #[arg(long)]
        branch: Option<String>,
        /// How many days it lasts, up to 30 [default: 7]
        #[arg(long)]
        days: Option<String>,
    },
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
    },
    /// Read what a project's apps did by the minute: requests, latency, bytes sent, CPU and memory
    Metrics {
        /// The project's name [default: the one `weft link` linked this folder to]
        project: Option<String>,
        /// Only this deployment's minutes (its id, from `weft deployments list`)
        #[arg(long)]
        deployment: Option<String>,
        /// How many minutes back, the one in progress included (at most 1440, a day)
        #[arg(long, default_value_t = 60)]
        minutes: u64,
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
    /// Connect DigitalOcean, Hetzner or Vultr accounts so Weft can create servers in them
    #[command(subcommand)]
    Clouds(CloudsCommand),
    /// The team's own S3 bucket: where builds and snapshots are kept, so an app moves between servers
    #[command(subcommand)]
    Storage(StorageCommand),
    /// What the platform did on its own, or would have done, and why: every autoscaling action
    Activity,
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
    /// Set a variable for production, previews or both; it applies from the next deploy
    Set {
        /// The project's name
        project: String,
        /// The variable's name, such as DATABASE_URL
        key: String,
        /// The value; read from standard input when left out, so it stays out of shell history
        value: Option<String>,
        /// production, preview, or both comma-separated [default: both]
        #[arg(long)]
        environment: Option<String>,
        /// Say what would change, and change nothing
        #[arg(long)]
        dry_run: bool,
    },
    /// Remove a variable from every environment; it applies from the next deploy
    Unset {
        /// The project's name
        project: String,
        /// The variable's name
        key: String,
        /// Say whether anything would be removed, and remove nothing
        #[arg(long)]
        dry_run: bool,
    },
    /// Print every variable's value in one environment, as a .env file
    Pull {
        /// The project's name [default: the one `weft link` linked this folder to]
        project: Option<String>,
        /// production or preview
        #[arg(long, default_value = "production")]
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
    },
    /// Change a project's settings: where it lives applies from its next deploy, when it freezes at once
    Update {
        /// The project's name
        name: String,
        /// Where in the repository the project lives, such as web/site; "" for the repository's root
        #[arg(long)]
        root_directory: Option<String>,
        /// When its previews freeze once nobody opens them: idle minutes (1 to 10080), never, or default
        #[arg(long)]
        freeze_previews: Option<String>,
        /// When production freezes once nobody opens it: idle minutes (1 to 10080), never, or default (never)
        #[arg(long)]
        freeze_production: Option<String>,
    },
    /// List the team's projects
    List,
    /// Show one project and its URL
    Get {
        /// The project's name
        name: String,
    },
}

#[cfg(test)]
mod tests {
    use clap::CommandFactory;
    use weft_contracts::OPERATIONS;

    use super::*;

    /// CLI parity: every operation in the contract is a command.
    #[test]
    fn has_a_command_for_every_operation() {
        let root = Cli::command();
        for op in OPERATIONS {
            let mut command = &root;
            for word in op.cli {
                command = command
                    .find_subcommand(word)
                    .unwrap_or_else(|| panic!("`weft {}` is missing for {}", op.cli.join(" "), op.id));
            }
        }
    }

    /// Every flag in the contract (`dry_run`) is a switch on its command (`--dry-run`), so no surface lacks it.
    #[test]
    fn has_every_flag_the_contract_gives_an_operation() {
        let root = Cli::command();
        for op in OPERATIONS {
            let command = op.cli.iter().fold(&root, |c, word| c.find_subcommand(word).unwrap());
            for input in op.inputs.iter().filter(|i| i.flag) {
                let long = input.name.replace('_', "-");
                let arg = command.get_arguments().find(|a| a.get_long() == Some(long.as_str()));
                let arg = arg.unwrap_or_else(|| panic!("`weft {}` lacks --{long}", op.cli.join(" ")));
                assert!(matches!(arg.get_action(), clap::ArgAction::SetTrue), "--{long} is not a switch");
            }
        }
    }

    #[test]
    fn checks_its_own_definition() {
        Cli::command().debug_assert();
    }
}
