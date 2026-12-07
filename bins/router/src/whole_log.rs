//! A project's whole log (decision 0085), answered at `/.weft/logs?grant=…` on a host this server routes, to a grant
//! the control plane signed for that host: plain text, `<time> <process> <text>` per line, oldest first, streamed from
//! the files the agent keeps. Anything else is the answer a project with no log here gets, so nothing about the
//! server shows; and since the grant is in the address, the answer is never stored and sends no referrer.

use std::convert::Infallible;
use std::io::BufRead;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::task::{Context, Poll};

use axum::body::{Body, Bytes};
use axum::http::{HeaderValue, Method, StatusCode, Uri, header};
use axum::response::{IntoResponse, Response};
use hyper::body::Frame;
use weft_adapter_crypto::Ed25519Check;
use weft_contracts::{AgentLogLine, Kept, RouterGrant, WHOLE_LOG_DIR, whole_log_line};
use weft_domain::ProjectId;
use weft_ports::SignatureCheck;

use crate::proxy::plain as text;
use crate::state::RouterState;

/// How much text is sent at a time.
const CHUNK: usize = 64 * 1024;

/// The answer to `method` on `uri`, asked on `host`, which routes `project`. It must run within the router's runtime:
/// it reads the files on a thread of the runtime's own, as the body is sent.
pub(crate) fn answer(state: &RouterState, host: &str, project: &str, method: &Method, uri: &Uri) -> Response {
    if method != Method::GET && method != Method::HEAD {
        return text(StatusCode::METHOD_NOT_ALLOWED, "a whole log answers GET and HEAD only");
    }
    let Some(project) = granted(state, host, project, uri, Kept::Logs) else { return missing() };
    let files = files(&state.data_dir().join(WHOLE_LOG_DIR).join(project.as_str()));
    if files.is_empty() {
        return missing();
    }
    let body = if method == Method::HEAD {
        Body::empty()
    } else {
        let (send, lines) = tokio::sync::mpsc::channel(4);
        tokio::task::spawn_blocking(move || read(&files, &send));
        Body::new(Lines(lines))
    };
    let mut response = (StatusCode::OK, body).into_response();
    let headers = response.headers_mut();
    for (name, value) in [
        (header::CONTENT_TYPE, "text/plain; charset=utf-8"),
        (header::CACHE_CONTROL, "no-store"),
        (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
        (header::CONTENT_SECURITY_POLICY, "sandbox"),
        (header::REFERRER_POLICY, "no-referrer"),
    ] {
        headers.insert(name, HeaderValue::from_static(value));
    }
    headers.insert("x-robots-tag", HeaderValue::from_static("noindex"));
    response
}

/// The project a good grant for what `kept` names in the request opens: signed with the key the routing table names,
/// for this host and the project it routes, still current.
pub(crate) fn granted(
    state: &RouterState,
    host: &str,
    routed: &str,
    uri: &Uri,
    kept: Kept,
) -> Option<ProjectId> {
    let key = state.signing_key()?;
    let text = crate::preview::query(uri, "grant")?;
    let grant =
        RouterGrant::decode(&text, kept, |json, signature| Ed25519Check.verify(&key, json, signature))?;
    if grant.project != routed || !grant.holds(host, state.clock.now()) {
        return None;
    }
    ProjectId::parse(&grant.project).ok()
}

/// A project's files of lines, oldest first by the time each one's first line was written; never a link.
fn files(dir: &Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(dir) else { return Vec::new() };
    let mut files: Vec<(u64, PathBuf)> = entries
        .filter_map(Result::ok)
        .filter_map(|entry| {
            let path = entry.path();
            let start = path.file_name()?.to_str()?.strip_suffix(".jsonl")?.parse::<u64>().ok()?;
            entry.file_type().ok().filter(std::fs::FileType::is_file)?;
            Some((start, path))
        })
        .collect();
    files.sort();
    files.into_iter().map(|(_, path)| path).collect()
}

/// Sends the files' lines as text, a chunk at a time, until they end or nobody is reading. A file the agent has let go
/// of since is passed over, and a line that is not one of its lines is left out.
fn read(files: &[PathBuf], send: &tokio::sync::mpsc::Sender<Bytes>) {
    let mut chunk = String::with_capacity(CHUNK);
    for path in files {
        let Ok(file) = std::fs::File::open(path) else { continue };
        for json in std::io::BufReader::new(file).lines() {
            let Ok(json) = json else { break };
            let Ok(line) = serde_json::from_str::<AgentLogLine>(&json) else { continue };
            chunk.push_str(&whole_log_line(&line));
            chunk.push('\n');
            if chunk.len() >= CHUNK && send.blocking_send(Bytes::from(std::mem::take(&mut chunk))).is_err() {
                return;
            }
        }
    }
    if !chunk.is_empty() {
        let _ = send.blocking_send(Bytes::from(chunk));
    }
}

/// The body: what `read` sends, as it sends it.
struct Lines(tokio::sync::mpsc::Receiver<Bytes>);

impl hyper::body::Body for Lines {
    type Data = Bytes;
    type Error = Infallible;

    fn poll_frame(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
    ) -> Poll<Option<Result<Frame<Bytes>, Infallible>>> {
        self.0.poll_recv(cx).map(|chunk| chunk.map(|bytes| Ok(Frame::data(bytes))))
    }
}

fn missing() -> Response {
    text(StatusCode::NOT_FOUND, "No such log here.")
}

#[cfg(test)]
#[path = "whole_log_tests.rs"]
mod tests;
