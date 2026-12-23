//! `weft blobs`: a project's files in its team's own bucket, moved by URLs the control plane signs (decision 0058).

use std::path::PathBuf;

use clap::Subcommand;

#[derive(Debug, Subcommand)]
pub enum BlobsCommand {
    /// Put a file into the project's blobs, straight into the team's bucket: Weft signs the upload and never
    /// carries the file. Replaces any file at that path. The file may be 5 GiB at most, S3's own limit for one sent in
    /// one piece
    Put {
        /// The project's name [default: WEFT_PROJECT, then the one `weft link` linked this folder to]
        project: Option<String>,
        /// The file to put
        #[arg(long)]
        file: PathBuf,
        /// Where it goes within the project, such as avatars/ada.png
        #[arg(long)]
        path: String,
    },
    /// Fetch a file from the project's blobs into a file here
    Get {
        /// The project's name [default: WEFT_PROJECT, then the one `weft link` linked this folder to]
        project: Option<String>,
        /// Where the file is within the project, such as avatars/ada.png
        #[arg(long)]
        path: String,
        /// Where to write it; an existing file is replaced
        #[arg(long)]
        out: PathBuf,
    },
    /// Print a URL that fetches one file, for anyone who holds it, until it expires: hand it to a browser or a
    /// colleague, never to a log
    Url {
        /// The project's name [default: WEFT_PROJECT, then the one `weft link` linked this folder to]
        project: Option<String>,
        /// Where the file is within the project, such as avatars/ada.png
        #[arg(long)]
        path: String,
        /// Seconds the URL lasts, 1 to 604800 (7 days) [default: 3600]
        #[arg(long)]
        expires: Option<String>,
    },
    /// List the project's files by path, with their sizes and when each was written: the first thousand
    List {
        /// The project's name [default: WEFT_PROJECT, then the one `weft link` linked this folder to]
        project: Option<String>,
        /// Only the paths that start with this, such as avatars/
        #[arg(long)]
        prefix: Option<String>,
    },
    /// Remove a file from the project's blobs
    Rm {
        /// The project's name [default: WEFT_PROJECT, then the one `weft link` linked this folder to]
        project: Option<String>,
        /// Where the file is within the project, such as avatars/ada.png
        #[arg(long)]
        path: String,
    },
}
