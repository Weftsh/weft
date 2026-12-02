//! The command line, as clap parses it. Every operation in `weft_contracts::OPERATIONS` has a command here;
//! `tests::has_a_command_for_every_operation` fails otherwise.

use clap::{Parser, Subcommand};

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
        /// The project's name
        project: String,
        /// The branch to deploy [default: the production branch]
        #[arg(long)]
        branch: Option<String>,
        /// The commit to deploy [default: the branch's latest]
        #[arg(long)]
        commit: Option<String>,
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
        /// The project's name
        project: String,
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
        /// The project's name
        project: String,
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
    /// Sign in with GitHub in the browser, and keep a token of your own for this control plane
    Login {
        /// Print the sign-in address without opening a browser
        #[arg(long)]
        no_browser: bool,
    },
    /// Forget the token `weft login` kept for this control plane
    Logout,
    /// Say who the API takes you to be: a member's GitHub login, or the operator's token
    Whoami,
    /// Add, list and remove the team's members, by GitHub login
    #[command(subcommand)]
    Members(MembersCommand),
    /// Who may open a project's previews, and whether production asks for sign-in too
    #[command(subcommand)]
    Access(AccessCommand),
    /// Connect DigitalOcean, Hetzner or Vultr accounts so Weft can create servers in them
    #[command(subcommand)]
    Clouds(CloudsCommand),
    /// What the platform did on its own, or would have done, and why: every autoscaling action
    Activity,
    /// Move a project here from another host
    #[command(subcommand)]
    Import(ImportCommand),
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
pub enum CloudsCommand {
    /// Connect an account: the token comes from the provider's own variable (DIGITALOCEAN_TOKEN, HCLOUD_TOKEN,
    /// VULTR_API_KEY) or is piped in, never a flag
    Connect {
        /// digitalocean, hetzner or vultr
        provider: String,
        /// Where to create servers, as the provider names it (fra1, nbg1, ams)
        #[arg(long)]
        region: String,
        /// The most servers Weft may run in the account
        #[arg(long)]
        max_servers: String,
    },
    /// List the connected accounts and the servers Weft made in each
    List,
    /// Forget an account's token, once Weft runs no servers in it
    Disconnect {
        /// digitalocean, hetzner or vultr
        provider: String,
    },
    /// Set how the autoscaler treats an account: on, dry-run (only says what it would do) or off
    Scaling {
        /// digitalocean, hetzner or vultr
        provider: String,
        /// on, dry-run or off
        mode: String,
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
        /// The project's name
        project: String,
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
    },
    /// Remove a variable from every environment; it applies from the next deploy
    Unset {
        /// The project's name
        project: String,
        /// The variable's name
        key: String,
    },
    /// Print every variable's value in one environment, as a .env file
    Pull {
        /// The project's name
        project: String,
        /// production or preview
        #[arg(long, default_value = "production")]
        environment: String,
    },
}

#[derive(Debug, Subcommand)]
pub enum ServersCommand {
    /// List the servers whose agents have connected, and whether each is online
    List,
    /// Connect a server over SSH: Weft makes it a key of its own and says how to add it
    Connect {
        /// The server's host name or IP address
        host: String,
        /// The user to connect as [default: root]
        #[arg(long)]
        user: Option<String>,
        /// The SSH port [default: 22]
        #[arg(long)]
        port: Option<String>,
    },
    /// Print the script that installs Weft on a connected server, to pipe into a root shell there
    InstallScript {
        /// The server's id, from `weft servers connect`
        id: String,
    },
    /// Install Weft on a connected server over SSH: check it first, then install the agent and router
    Install {
        /// The server's id, from `weft servers connect`
        id: String,
    },
    /// Create a server in a connected cloud account; it installs Weft on its first boot
    Create {
        /// digitalocean, hetzner or vultr
        provider: String,
    },
    /// Destroy a server Weft created in a cloud account
    Destroy {
        /// The server's id, from `weft servers list`
        id: String,
    },
}

#[derive(Debug, Subcommand)]
pub enum DeploymentsCommand {
    /// List a project's deployments, newest first, with the one production serves
    List {
        /// The project's name
        project: String,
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
    /// Change a project's settings; they apply from its next deploy
    Update {
        /// The project's name
        name: String,
        /// Where in the repository the project lives, such as web/site; "" for the repository's root
        #[arg(long)]
        root_directory: Option<String>,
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

    #[test]
    fn checks_its_own_definition() {
        Cli::command().debug_assert();
    }
}
