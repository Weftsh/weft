//! `weft deployments`: a project's deployments, and what each one's build printed.

use clap::Subcommand;

#[derive(Debug, Subcommand)]
pub enum DeploymentsCommand {
    /// List a project's deployments, newest first, with the one production serves
    List {
        /// The project's name [default: the one `weft link` linked this folder to]
        project: Option<String>,
    },
    /// Read what a deployment's build printed, with secrets redacted
    Logs {
        /// The project's name
        project: String,
        /// The deployment's id, from `weft deployments list`
        deployment: String,
        /// How many of the newest lines to show [default: all that is kept, up to 2000]
        #[arg(long)]
        lines: Option<usize>,
        /// Only lines after this one (a `seq`, from `--json`)
        #[arg(long)]
        after: Option<u64>,
    },
}
