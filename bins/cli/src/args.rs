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
