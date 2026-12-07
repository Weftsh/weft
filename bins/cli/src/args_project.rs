//! A project's bypass tokens, custom domains and variables on the command line: `weft bypass`, `weft domains`
//! and `weft env`.

use clap::Subcommand;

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
        /// The value; read from standard input when left out, so it stays out of shell history
        value: Option<String>,
        /// production, preview, or both comma-separated [default: both]
        #[arg(long)]
        environment: Option<String>,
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
}
