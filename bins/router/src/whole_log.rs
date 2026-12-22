//! A project's whole log (decision 0085), answered at `/.weft/logs?grant=…` on a host this server routes, to a grant
//! the control plane signed for that host: plain text, `<time> <process> <text>` per line, oldest first, streamed from
//! the files the agent keeps. Anything else is the answer a project with no log here gets, so nothing about the
//! server shows; and since the grant is in the address, the answer is never stored and sends no referrer.

use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Lines};
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::task::{Context, Poll};
use std::time::Duration;

use axum::body::{Body, Bytes};
use axum::http::{HeaderValue, Method, StatusCode, Uri, header};
use axum::response::{IntoResponse, Response};
use hyper::body::Frame;
use tokio::sync::mpsc;
use weft_contracts::{AgentLogLine, Kept, RouterGrant, WHOLE_LOG_DIR, whole_log_line};
use weft_domain::ProjectId;

use crate::proxy::plain as text;
use crate::state::RouterState;

/// How much text is sent at a time.
const CHUNK: usize = 64 * 1024;

/// How many pieces wait to be sent while the reader takes the ones before them.
const WAITING: usize = 4;

/// How many read one project's whole log at a time: every reader has files open and pieces waiting for it.
const READERS: usize = 8;

/// How long a reader may leave the pieces waiting for it before it is let go. Long, as an honest one does pause: a
/// browser whose person has not said yet where to save it, or a `weft logs --whole` of before it read ahead, which
/// takes each server's lines only as their time comes.
const TAKEN_WITHIN: Duration = Duration::from_secs(10 * 60);

/// Who reads the projects' whole logs now.
#[derive(Debug)]
pub(crate) struct Readers {
    /// How many read each project's, by its id.
    pub(crate) reading: Arc<Mutex<BTreeMap<String, usize>>>,
    pub(crate) taken_within: Duration,
}

impl Default for Readers {
    fn default() -> Self {
        Self { reading: Arc::default(), taken_within: TAKEN_WITHIN }
    }
}

/// One reader of a project's whole log, counted until dropped.
#[derive(Debug)]
struct Reader {
    reading: Arc<Mutex<BTreeMap<String, usize>>>,
    project: String,
}

impl Readers {
    /// Counts one more reader of `project`'s, unless as many as may already read it.
    fn one_more(&self, project: &str) -> Option<Reader> {
        let mut reading = self.reading.lock().unwrap_or_else(PoisonError::into_inner);
        let now = reading.entry(project.to_owned()).or_default();
        if *now >= READERS {
            return None;
        }
        *now += 1;
        Some(Reader { reading: Arc::clone(&self.reading), project: project.to_owned() })
    }
}

impl Drop for Reader {
    fn drop(&mut self) {
        let mut reading = self.reading.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(now) = reading.get_mut(&self.project) {
            *now = now.saturating_sub(1);
            if *now == 0 {
                reading.remove(&self.project);
            }
        }
    }
}

/// The answer to `method` on `uri`, asked on `host`, which routes `project`. It must run within the router's runtime:
/// a task of its own reads the files as the body is sent.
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
        let Some(reader) = state.whole_logs.one_more(project.as_str()) else { return busy() };
        let (pieces, taken) = mpsc::channel(WAITING);
        let whole = Arc::new(AtomicBool::new(false));
        tokio::spawn(send(files, pieces, state.whole_logs.taken_within, Arc::clone(&whole), reader));
        Body::new(Pieces { taken, whole })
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

/// The project a good grant for what `kept` names in the request opens: signed under a key the routing table names,
/// for this host and the project it routes, still current.
pub(crate) fn granted(
    state: &RouterState,
    host: &str,
    routed: &str,
    uri: &Uri,
    kept: Kept,
) -> Option<ProjectId> {
    let text = crate::preview::query(uri, "grant")?;
    let grant = RouterGrant::decode(&text, kept, |json, signature| state.signed(json, signature))?;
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

/// Sends the files' lines as text, a piece at a time, until they end (`whole` then says so), nobody is reading, or the
/// reader has taken none for `taken_within`. Each piece is read on a thread that is given back before the piece waits
/// for its reader: every file the router serves is read on those threads, and none may wait for as long as a reader
/// likes.
async fn send(
    files: Vec<PathBuf>,
    pieces: mpsc::Sender<Bytes>,
    taken_within: Duration,
    whole: Arc<AtomicBool>,
    _reader: Reader,
) {
    let mut log = Log { files: files.into_iter(), open: None };
    loop {
        let read = tokio::task::spawn_blocking(move || {
            let piece = log.piece();
            (log, piece)
        });
        let Ok((read_on, piece)) = read.await else { return };
        log = read_on;
        let Some(piece) = piece else {
            whole.store(true, Ordering::Release);
            return;
        };
        if !matches!(tokio::time::timeout(taken_within, pieces.send(piece)).await, Ok(Ok(()))) {
            return;
        }
    }
}

/// A project's lines, read as they are asked for: the file open now, and those after it.
struct Log {
    files: std::vec::IntoIter<PathBuf>,
    open: Option<Lines<BufReader<std::fs::File>>>,
}

impl Log {
    /// The next lines as text, some `CHUNK` of them; `None` once they have all been read. A file the agent has let go of
    /// since is passed over, and a line that is not one of its lines is left out.
    fn piece(&mut self) -> Option<Bytes> {
        let mut piece = String::with_capacity(CHUNK);
        while piece.len() < CHUNK {
            let Some(lines) = &mut self.open else {
                let Some(path) = self.files.next() else { break };
                self.open = std::fs::File::open(path).ok().map(|file| BufReader::new(file).lines());
                continue;
            };
            let Some(Ok(json)) = lines.next() else {
                self.open = None;
                continue;
            };
            let Ok(line) = serde_json::from_str::<AgentLogLine>(&json) else { continue };
            piece.push_str(&whole_log_line(&line));
            piece.push('\n');
        }
        (!piece.is_empty()).then(|| Bytes::from(piece))
    }
}

/// The body: what `send` reads, as the reader takes it. One let go before the end is told so by an answer cut off,
/// never by one that looks whole.
struct Pieces {
    taken: mpsc::Receiver<Bytes>,
    whole: Arc<AtomicBool>,
}

impl hyper::body::Body for Pieces {
    type Data = Bytes;
    type Error = std::io::Error;

    fn poll_frame(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
    ) -> Poll<Option<Result<Frame<Bytes>, std::io::Error>>> {
        let whole = Arc::clone(&self.whole);
        self.taken.poll_recv(cx).map(|piece| match piece {
            Some(piece) => Some(Ok(Frame::data(piece))),
            None if whole.load(Ordering::Acquire) => None,
            None => Some(Err(std::io::Error::other("the rest of the log was not taken in time"))),
        })
    }
}

fn busy() -> Response {
    let mut response = text(
        StatusCode::SERVICE_UNAVAILABLE,
        "As many as may read this log at a time already do. Try again in a minute.",
    );
    response.headers_mut().insert(header::RETRY_AFTER, HeaderValue::from_static("60"));
    response
}

fn missing() -> Response {
    text(StatusCode::NOT_FOUND, "No such log here.")
}

#[cfg(test)]
#[path = "whole_log_tests.rs"]
mod tests;
