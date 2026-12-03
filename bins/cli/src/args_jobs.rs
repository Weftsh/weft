//! `weft jobs`: a project's background jobs, POSTed to its production app once due (decision 0057).

use clap::Subcommand;

#[derive(Debug, Subcommand)]
pub enum JobsCommand {
    /// Queue a job: production's server POSTs the payload to the path once it is due, and again until the app
    /// answers 2xx, a few times at most. Inside a production app, its WEFT_TOKEN and WEFT_PROJECT are enough
    Enqueue {
        /// The project's name [default: WEFT_PROJECT, then the one `weft link` linked this folder to]
        project: Option<String>,
        /// Where in the app it is POSTed, such as /api/send-email
        #[arg(long)]
        path: String,
        /// What it carries, sent as the request's body (JSON is marked as such), at most 64 KiB
        #[arg(long)]
        payload: Option<String>,
        /// Seconds before its first delivery, up to 30 days [default: 0]
        #[arg(long)]
        delay: Option<String>,
        /// How many times at most it is delivered, 1 to 10 [default: 5]
        #[arg(long)]
        attempts: Option<String>,
    },
    /// List a project's newest jobs: each one's state, deliveries and the app's last answer, never its payload
    List {
        /// The project's name [default: WEFT_PROJECT, then the one `weft link` linked this folder to]
        project: Option<String>,
    },
}
