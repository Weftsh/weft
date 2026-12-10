//! `weft networks`: a team's private networks, whose projects reach each other at `http://<project>.internal`
//! and nothing else does that way (decision 0167).

use clap::Subcommand;

#[derive(Debug, Subcommand)]
pub enum NetworksCommand {
    /// List the team's private networks and the projects each holds
    List,
    /// Show the projects a network holds, and what a preview with no partner of its branch reaches
    Show {
        /// The network's name
        network: String,
    },
    /// Make a private network: the projects it holds reach each other at http://<project>.internal
    Create {
        /// Lowercase letters, digits and hyphens, up to 30
        name: String,
    },
    /// Delete a network: its projects no longer reach each other through it
    Delete {
        /// The network's name
        network: String,
    },
    /// Put projects in a network: each reaches the others there, and they reach it
    Add {
        /// The network's name
        network: String,
        /// The projects' names
        #[arg(required = true)]
        project: Vec<String>,
    },
    /// Take a project out of a network: it and the others there no longer reach each other
    Remove {
        /// The network's name
        network: String,
        /// The project's name
        project: String,
    },
    /// Let a preview whose branch another project lacks call that project's production (on), or refuse it (off)
    PreviewsReachProduction {
        /// The network's name
        network: String,
        /// on or off
        state: String,
    },
}
