//! `weft deploy`, `weft deployments` (a project's deployments, and what each one's build printed), `weft previews`
//! (a branch's preview removed, decision 0258) and `weft uploads` (a folder's archive sent by hand, decision 0096).

use std::path::PathBuf;

use clap::{Args, Subcommand};

#[derive(Debug, Args)]
pub struct DeployArgs {
    /// The project's name [default: the one `weft link` linked this folder to]
    pub project: Option<String>,
    /// The branch to deploy [default: the production branch]
    #[arg(long)]
    pub branch: Option<String>,
    /// The commit to deploy, by its full id [default: the branch's latest]
    #[arg(long, conflicts_with_all = ["folder", "upload"])]
    pub commit: Option<String>,
    /// Deploy this folder as it is on this machine, committed or not, in place of the repository: packed as
    /// `git add -A` would commit it, or outside git everything but .git, node_modules, .weft and .env files
    #[arg(long, conflicts_with = "upload")]
    pub folder: Option<PathBuf>,
    /// Deploy an archive already sent with `weft uploads create`, in place of the repository
    #[arg(long)]
    pub upload: Option<String>,
    /// Say what the deploy would do, and deploy nothing
    #[arg(long)]
    pub dry_run: bool,
}

#[derive(Debug, Subcommand)]
pub enum UploadsCommand {
    /// Say where to PUT a folder's archive (a gzipped tar of it under build/) for 15 minutes, to deploy it with
    /// `weft deploy --upload`
    Create {
        /// The project's name [default: the one `weft link` linked this folder to]
        project: Option<String>,
        /// The archive's size in bytes, at most 104857600 (100 MB)
        #[arg(long)]
        bytes: u64,
        /// The archive's SHA-256, as 64 lowercase hex digits
        #[arg(long)]
        sha256: String,
    },
}

#[derive(Debug, Subcommand)]
pub enum PreviewsCommand {
    /// Remove a branch's preview at once: its address stops answering and its app stops, until the branch is deployed
    /// again. What production serves or can be rolled back to stays
    Remove {
        /// The project's name
        project: String,
        /// The branch whose preview goes, never the production branch
        branch: String,
    },
}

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
