//! `weft blobs` (decision 0058): a project's files in its team's own bucket. `put` and `get` ask the control plane
//! for a URL signed for that one file and move the bytes straight to or from the bucket themselves, never sending
//! the Weft token there; `url` prints such a URL, `list` and `rm` are asked of the control plane. `--json` gives what
//! the API answers, or for `put` and `get` what was moved.

use std::fs::File;
use std::io::ErrorKind;
use std::path::Path;
use std::time::{Duration, Instant};

use serde::Serialize;
use weft_contracts::{ApiError, BlobList, BlobRemoved, ErrorCode, SignedBlob, UploadBlob};
use weft_domain::PROJECT_VARIABLE;
use weft_ports::{MOST_REFUSAL, Unread, copy_at_most, text_at_most};
use weft_reach::Trust;

use crate::Done;
use crate::args::BlobsCommand;
use crate::client::{Client, segment};
use crate::link;
use crate::tables::{bytes, columns};
use crate::uptime::span;
use crate::whole;
use crate::within::within;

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
            // Before the control plane is asked. A relative path is the shell's: from the folder the command runs in.
            let (file, size) = to_send(&folder.join(file))?;
            let signed: SignedBlob = client.post(&route(&project), &UploadBlob { path })?;
            BlobsDone::Put(put(client.trust(), &project, &signed, file, size)?)
        }
        BlobsCommand::Get { project, path, out } => {
            let project = named(project)?;
            let signed: SignedBlob =
                client.get(&format!("{}/url?path={}", route(&project), segment(&path)))?;
            let mut got = get(client.trust(), &project, &signed, &folder.join(&out), LARGEST)?;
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

/// The slowest link worth waiting on, in bytes a second: the pace `crates/adapters/s3/src/limits.rs` names.
const SLOWEST: u64 = 32 * 1024;

/// What a bucket has to be reached and to answer in, whatever the size: all that a small file may take.
const ANSWERS_WITHIN: Duration = Duration::from_secs(2 * 60);

/// How long moving `size` bytes to or from a bucket may take.
pub(crate) fn time_for(size: u64) -> Duration {
    ANSWERS_WITHIN.saturating_add(Duration::from_secs(size / SLOWEST))
}

/// A client for the bucket alone, for one call that moves up to `size` bytes: it carries no token, as the signed URL is
/// all the bucket needs.
pub(crate) fn bucket(trust: &Trust, size: u64) -> ureq::Agent {
    trust.agent(|config| {
        config
            .http_status_as_error(false)
            .timeout_connect(Some(ANSWERS_WITHIN))
            .timeout_global(Some(time_for(size)))
    })
}

/// The refusal of `what`, larger than the `most` moved in one piece: by its size, where that is known.
fn too_large(what: &str, size: Option<u64>, most: u64) -> ApiError {
    let is = size.map_or_else(|| "is".to_owned(), |size| format!("is {},", over(size)));
    let most = bytes(most);
    let why = format!("{what} {is} larger than the {most} that `weft blobs` moves in one piece");
    ApiError::new(ErrorCode::InvalidInput, why)
}

/// A size that is over a limit, to a tenth of a GiB and rounded up, so that it never reads as the limit itself.
fn over(size: u64) -> String {
    const GIB: u64 = 1024 * 1024 * 1024;
    if size < GIB {
        return bytes(size);
    }
    let tenths = size.saturating_mul(10).div_ceil(GIB);
    format!("{}.{} GiB", tenths / 10, tenths % 10)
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

/// The file at `from` and its size, refused when it is more than a bucket takes in one piece.
fn to_send(from: &Path) -> Result<(File, u64), ApiError> {
    let opened = File::open(from).and_then(|file| file.metadata().map(|meta| (file, meta.len())));
    let (file, size) = opened.map_err(|error| {
        ApiError::new(ErrorCode::InvalidInput, format!("cannot read {}: {error}", from.display()))
    })?;
    if size > LARGEST {
        return Err(too_large(&from.display().to_string(), Some(size), LARGEST));
    }
    Ok((file, size))
}

fn put(trust: &Trust, project: &str, signed: &SignedBlob, file: File, size: u64) -> Result<Moved, ApiError> {
    let mut answer =
        bucket(trust, size).put(&signed.url).send(file).map_err(|error| unreachable(&signed.url, &error))?;
    let status = answer.status().as_u16();
    if !(200..300).contains(&status) {
        let body = text_at_most(answer.body_mut().as_reader(), MOST_REFUSAL).unwrap_or_default();
        let why = format!("the bucket refused {} ({})", signed.path, refused(status, &body));
        return Err(ApiError::new(ErrorCode::Unavailable, why));
    }
    Ok(Moved { project: project.to_owned(), path: signed.path.clone(), size, out: None })
}

/// Fetches the file into `out`, refused when it is over `most` bytes (`LARGEST`, or fewer in a test).
fn get(trust: &Trust, project: &str, signed: &SignedBlob, out: &Path, most: u64) -> Result<Moved, ApiError> {
    // How much there is to wait for is known once the bucket has begun to answer, which is soon whatever the size.
    let asked =
        bucket(trust, most).get(&signed.url).config().timeout_recv_response(Some(ANSWERS_WITHIN)).build();
    let mut answer = asked.call().map_err(|error| unreachable(&signed.url, &error))?;
    let status = answer.status().as_u16();
    if status == 404 {
        return Err(ApiError::new(ErrorCode::NotFound, format!("there is no blob at {}", signed.path)));
    }
    if !(200..300).contains(&status) {
        let body = text_at_most(answer.body_mut().as_reader(), MOST_REFUSAL).unwrap_or_default();
        let why = format!("the bucket would not hand over {} ({})", signed.path, refused(status, &body));
        return Err(ApiError::new(ErrorCode::Unavailable, why));
    }
    let length = answer.body().content_length();
    let refusal = |size| {
        let mut refusal = too_large(&signed.path, size, most);
        refusal.message.push_str(": fetch it with the URL that `weft blobs url` prints");
        refusal
    };
    if length.is_some_and(|length| length > most) {
        return Err(refusal(length));
    }
    let time = time_for(length.unwrap_or(most));
    let until = Instant::now() + time;
    // Written beside the file first, so a download cut off half-way never replaces it.
    let written = whole::write_with(out, whole::SHARED, |file| {
        copy_at_most(within(answer.into_body().into_reader(), until), file, most)
            .map_err(std::io::Error::other)
    });
    let size = written.map_err(|error| match error.get_ref().and_then(|why| why.downcast_ref()) {
        Some(Unread::TooLong(_)) => refusal(None),
        Some(Unread::BrokenOff(why)) if why.kind() == ErrorKind::TimedOut => {
            let time = span(u64::try_from(time.as_millis()).unwrap_or(u64::MAX));
            let why = format!("the bucket did not send all of {} within {time}", signed.path);
            ApiError::new(ErrorCode::Unavailable, why)
        }
        _ => ApiError::new(ErrorCode::Internal, format!("cannot write {}: {error}", out.display())),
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
#[path = "blobs_tests.rs"]
mod tests;
