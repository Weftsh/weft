//! `weft blobs` (decision 0058): a project's files in its team's own bucket. `put` and `get` ask the control plane
//! for a URL signed for that one file and move the bytes straight to or from the bucket themselves, never sending
//! the Weft token there; `url` prints such a URL, `list` and `rm` are asked of the control plane. `--json` gives what
//! the API answers, or for `put` and `get` what was moved.

use std::fs::File;
use std::path::{Path, PathBuf};

use serde::Serialize;
use weft_contracts::{ApiError, BlobList, BlobRemoved, ErrorCode, SignedBlob, UploadBlob};
use weft_domain::PROJECT_VARIABLE;
use weft_ports::{MOST_REFUSAL, Unread, copy_at_most, text_at_most};

use crate::Done;
use crate::args::BlobsCommand;
use crate::client::{Client, segment};
use crate::link;
use crate::tables::{bytes, columns};
use crate::uptime::span;

/// A file moved between here and the bucket.
#[derive(Debug, Serialize)]
pub(crate) struct Moved {
    pub project: String,
    pub path: String,
    pub size: u64,
    /// Where it was written, for `get`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub out: Option<String>,
}

/// What `weft blobs` did.
#[derive(Debug)]
pub(crate) enum BlobsDone {
    Put(Moved),
    Got(Moved),
    Url(SignedBlob),
    Listed(BlobList),
    Removed(BlobRemoved),
}

pub(crate) fn execute(
    client: &Client,
    command: BlobsCommand,
    env: &dyn Fn(&str) -> Option<String>,
    folder: &Path,
) -> Result<Done, ApiError> {
    // A production app is told its project (`WEFT_PROJECT`) as it is told its key, so it need not name it.
    let named =
        |project: Option<String>| link::project_or_linked(project.or_else(|| env(PROJECT_VARIABLE)), folder);
    let route = |project: &str| format!("/v1/projects/{}/blobs", segment(project));
    let done = match command {
        BlobsCommand::Put { project, file, path } => {
            let project = named(project)?;
            let signed: SignedBlob = client.post(&route(&project), &UploadBlob { path })?;
            // A relative path is the shell's: from the folder the command runs in.
            BlobsDone::Put(put(&project, &signed, &folder.join(file))?)
        }
        BlobsCommand::Get { project, path, out } => {
            let project = named(project)?;
            let signed: SignedBlob =
                client.get(&format!("{}/url?path={}", route(&project), segment(&path)))?;
            let mut got = get(&project, &signed, &folder.join(&out))?;
            got.out = Some(out.display().to_string()); // where it was written, as it was typed
            BlobsDone::Got(got)
        }
        BlobsCommand::Url { project, path, expires } => {
            let project = named(project)?;
            let mut asked = format!("{}/url?path={}", route(&project), segment(&path));
            if let Some(expires) = expires {
                asked = format!("{asked}&expires={}", segment(&expires));
            }
            BlobsDone::Url(client.get(&asked)?)
        }
        BlobsCommand::List { project, prefix } => {
            let project = named(project)?;
            let query = prefix.map(|prefix| format!("?prefix={}", segment(&prefix))).unwrap_or_default();
            BlobsDone::Listed(client.get(&format!("{}{query}", route(&project)))?)
        }
        BlobsCommand::Rm { project, path } => {
            let project = named(project)?;
            BlobsDone::Removed(client.delete(&format!("{}?path={}", route(&project), segment(&path)))?)
        }
    };
    Ok(Done::Blobs(done, crate::now_millis()))
}

/// The largest file a bucket takes in one piece, as `weft blobs put` sends it: S3's own limit.
const LARGEST: u64 = 5 * 1024 * 1024 * 1024;

/// How long one file may take: the largest, at a slow link's pace.
const MOVED_WITHIN: std::time::Duration = std::time::Duration::from_secs(12 * 60 * 60);

/// A client for the bucket alone: it carries no token, as the signed URL is all the bucket needs.
pub(crate) fn bucket() -> ureq::Agent {
    ureq::Agent::config_builder()
        .http_status_as_error(false)
        .timeout_global(Some(MOVED_WITHIN))
        .build()
        .into()
}

/// The scheme and host of a URL, never its path or signature: what an error may name.
fn origin(url: &str) -> &str {
    let after_scheme = url.find("://").map_or(0, |at| at + 3);
    url.get(after_scheme..)
        .and_then(|rest| rest.find(['/', '?']))
        .and_then(|end| url.get(..after_scheme + end))
        .unwrap_or(url)
}

pub(crate) fn unreachable(url: &str, error: &dyn std::fmt::Display) -> ApiError {
    ApiError::new(ErrorCode::Unavailable, format!("cannot reach the bucket at {}: {error}", origin(url)))
}

/// What S3 says went wrong, by its error code when it gives one: `AccessDenied`, `SignatureDoesNotMatch`.
pub(crate) fn refused(status: u16, body: &str) -> String {
    let code =
        body.split_once("<Code>").and_then(|(_, rest)| rest.split_once("</Code>")).map(|(code, _)| code);
    code.map_or_else(|| format!("{status}"), |code| format!("{status}, {code}"))
}

fn put(project: &str, signed: &SignedBlob, from: &Path) -> Result<Moved, ApiError> {
    let file = File::open(from).map_err(|error| {
        ApiError::new(ErrorCode::InvalidInput, format!("cannot read {}: {error}", from.display()))
    })?;
    let size = file.metadata().map(|meta| meta.len()).unwrap_or(0);
    let mut answer =
        bucket().put(&signed.url).send(file).map_err(|error| unreachable(&signed.url, &error))?;
    let status = answer.status().as_u16();
    if !(200..300).contains(&status) {
        let body = text_at_most(answer.body_mut().as_reader(), MOST_REFUSAL).unwrap_or_default();
        let why = format!("the bucket refused {} ({})", signed.path, refused(status, &body));
        return Err(ApiError::new(ErrorCode::Unavailable, why));
    }
    Ok(Moved { project: project.to_owned(), path: signed.path.clone(), size, out: None })
}

fn get(project: &str, signed: &SignedBlob, out: &Path) -> Result<Moved, ApiError> {
    let mut answer = bucket().get(&signed.url).call().map_err(|error| unreachable(&signed.url, &error))?;
    let status = answer.status().as_u16();
    if status == 404 {
        return Err(ApiError::new(ErrorCode::NotFound, format!("there is no blob at {}", signed.path)));
    }
    if !(200..300).contains(&status) {
        let body = text_at_most(answer.body_mut().as_reader(), MOST_REFUSAL).unwrap_or_default();
        let why = format!("the bucket would not hand over {} ({})", signed.path, refused(status, &body));
        return Err(ApiError::new(ErrorCode::Unavailable, why));
    }
    // Written beside the file first, so a download cut off half-way never replaces it.
    let part = PathBuf::from(format!("{}.weft-part", out.display()));
    let written = File::create(&part)
        .map_err(Unread::from)
        .and_then(|mut file| copy_at_most(answer.body_mut().as_reader(), &mut file, LARGEST));
    let kept = written.and_then(|size| Ok(std::fs::rename(&part, out).map(|()| size)?));
    let size = kept.map_err(|error| {
        let _gone = std::fs::remove_file(&part);
        ApiError::new(ErrorCode::Internal, format!("cannot write {}: {error}", out.display()))
    })?;
    // The caller says where it was written, in the words it was given.
    Ok(Moved { project: project.to_owned(), path: signed.path.clone(), size, out: None })
}

pub(crate) fn json(done: &BlobsDone) -> serde_json::Result<String> {
    match done {
        BlobsDone::Put(moved) | BlobsDone::Got(moved) => serde_json::to_string_pretty(moved),
        BlobsDone::Url(signed) => serde_json::to_string_pretty(signed),
        BlobsDone::Listed(list) => serde_json::to_string_pretty(list),
        BlobsDone::Removed(removed) => serde_json::to_string_pretty(removed),
    }
}

pub(crate) fn text(done: &BlobsDone, now: u64) -> String {
    match done {
        BlobsDone::Put(moved) => format!("Put {} ({})", moved.path, bytes(moved.size)),
        BlobsDone::Got(moved) => {
            format!("Got {} ({}) into {}", moved.path, bytes(moved.size), moved.out.as_deref().unwrap_or("-"))
        }
        // Only the URL, so a script can hand it on: `curl "$(weft blobs url shop --path a.png)"`.
        BlobsDone::Url(signed) => signed.url.clone(),
        BlobsDone::Listed(list) if list.blobs.is_empty() && list.prefix.is_empty() => format!(
            "{} has no blobs yet. Put one with `weft blobs put {} --file <file> --path <path>`.",
            list.project, list.project
        ),
        BlobsDone::Listed(list) if list.blobs.is_empty() => {
            format!("{} has no blobs under {}.", list.project, list.prefix)
        }
        BlobsDone::Listed(list) => listed(list, now),
        BlobsDone::Removed(removed) => format!("Removed {}", removed.path),
    }
}

fn listed(list: &BlobList, now: u64) -> String {
    let rows = list.blobs.iter().map(|blob| {
        let written =
            blob.modified.map_or_else(String::new, |at| format!("{} ago", span(now.saturating_sub(at))));
        vec![blob.path.clone(), bytes(blob.size), written]
    });
    let table = columns(&["PATH", "SIZE", "WRITTEN"], &rows.collect::<Vec<_>>());
    if list.more {
        format!("{table}\nMore match: these are the first {}. Narrow them with --prefix.", list.blobs.len())
    } else {
        table
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_the_bucket_and_never_the_signature_when_it_cannot_be_reached() {
        let url = "https://acme.s3.example/blobs/prj_1/a.png?X-Amz-Signature=abc";
        assert_eq!(origin(url), "https://acme.s3.example");
        let said = unreachable(url, &"connection refused").message;
        assert!(!said.contains("Signature") && said.contains("acme.s3.example"), "{said}");
    }

    #[test]
    fn says_s3s_reason_for_a_refusal() {
        let body = "<Error><Code>AccessDenied</Code><Message>Request has expired</Message></Error>";
        assert_eq!(refused(403, body), "403, AccessDenied");
        assert_eq!(refused(500, "oops"), "500");
    }
}
