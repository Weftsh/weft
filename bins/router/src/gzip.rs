//! A build's files as Vercel sends them: text worth compressing gzipped for a browser that takes it (once per file as
//! it is on disk, and kept), anything else a piece at a time as it is read (`FileBody`), an `ETag`, `304` for a file
//! the browser already has, and revalidated on every visit (`public, max-age=0, must-revalidate`) unless the deploy's
//! own headers say otherwise.

use std::collections::{HashMap, VecDeque};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

use axum::body::{Body, Bytes};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use flate2::Compression;
use flate2::write::GzEncoder;
use tokio::sync::Semaphore;
use weft_domain::negotiation::{file_tag, has_already, takes_encoding};

use crate::build_root::BuildRoot;
use crate::file_body::FileBody;

/// Shorter files are sent as they are: what gzip saves is less than a packet.
const SHORTEST: u64 = 1024;
/// Longer files are sent as they are, so one request cannot hold a core for long.
const LONGEST: u64 = 16 * 1024 * 1024;
/// What the kept copies may add up to; the oldest go first.
const KEPT: usize = 64 * 1024 * 1024;

/// A file as it is on disk: where, how long, and when it was written.
#[derive(Clone, PartialEq, Eq, Hash)]
struct Version {
    path: PathBuf,
    len: u64,
    written: u128,
}

/// On an answer that is one of the build's own files as it is on disk, and nothing the app or the router made: which,
/// however it was asked for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct FromFile {
    /// Its path in the folder the build is served from.
    pub(crate) name: PathBuf,
    pub(crate) len: u64,
}

/// Gzipped copies of the files sent so far, newest last; `None` where gzip saved nothing.
pub(crate) struct Gzipped {
    kept: Mutex<Kept>,
    /// A file is held whole while its copy is made: as many at once as there are processors to make them.
    making: Semaphore,
}

impl Default for Gzipped {
    fn default() -> Self {
        let processors = std::thread::available_parallelism().map_or(1, std::num::NonZero::get);
        Self { kept: Mutex::default(), making: Semaphore::new(processors) }
    }
}

/// What an entry takes in memory: its copy, if gzip saved anything, and its name, twice, with what the map adds. A file
/// not worth a copy counted for nothing, and so was remembered for good.
fn takes(version: &Version, copy: Option<&Bytes>) -> usize {
    copy.map_or(0, Bytes::len) + 2 * version.path.as_os_str().len() + 200
}

#[derive(Default)]
struct Kept {
    copies: HashMap<Version, Option<Bytes>>,
    order: VecDeque<Version>,
    bytes: usize,
}

impl Kept {
    fn keep(&mut self, version: Version, copy: Option<Bytes>) {
        self.bytes += takes(&version, copy.as_ref());
        match self.copies.insert(version.clone(), copy) {
            // Made twice at once: the one it takes the place of is let go.
            Some(before) => self.bytes = self.bytes.saturating_sub(takes(&version, before.as_ref())),
            None => self.order.push_back(version),
        }
        while self.bytes > KEPT {
            let Some(oldest) = self.order.pop_front() else { break };
            let Some(copy) = self.copies.remove(&oldest) else { continue };
            self.bytes = self.bytes.saturating_sub(takes(&oldest, copy.as_ref()));
        }
    }
}

impl Gzipped {
    /// The file at `found`, a build's file under `root`, of type `kind`, as the request's headers (`asked`) take it;
    /// `None` if it cannot be read, or if what is opened is not the build's own (`BuildRoot::open`).
    pub(crate) async fn file(
        &self,
        root: &BuildRoot,
        found: &Path,
        kind: &str,
        asked: &HeaderMap,
    ) -> Option<Response> {
        let (opened_root, opened) = (root.clone(), found.to_owned());
        let (file, meta) = tokio::task::spawn_blocking(move || opened_root.open(&opened)).await.ok()??;
        let written = meta.modified().ok().and_then(|at| at.duration_since(std::time::UNIX_EPOCH).ok());
        let version =
            Version { path: found.to_owned(), len: meta.len(), written: written.map_or(0, |d| d.as_nanos()) };
        let worth = worth_compressing(kind) && (SHORTEST..=LONGEST).contains(&version.len);
        let accepts = asked.get_all(header::ACCEPT_ENCODING).iter().filter_map(|v| v.to_str().ok());
        let gzip = worth && takes_encoding(accepts, "gzip");
        let mut headers = HeaderMap::new();
        if let Ok(kind) = HeaderValue::from_str(kind) {
            headers.insert(header::CONTENT_TYPE, kind);
        }
        headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("public, max-age=0, must-revalidate"));
        if worth {
            headers.insert(header::VARY, HeaderValue::from_static("Accept-Encoding"));
        }
        let tag = file_tag(version.len, version.written, gzip.then_some("gzip"));
        if let Ok(value) = HeaderValue::from_str(&tag) {
            headers.insert(header::ETAG, value);
        }
        let unchanged = asked.get(header::IF_NONE_MATCH).and_then(|v| v.to_str().ok());
        if unchanged.is_some_and(|names| has_already(names, &tag)) {
            return Some((StatusCode::NOT_MODIFIED, headers).into_response());
        }
        if gzip && let Some(copy) = self.copy(root, &version).await? {
            headers.insert(header::CONTENT_ENCODING, HeaderValue::from_static("gzip"));
            return Some((headers, copy).into_response());
        }
        // Said as well as known from the body, for `HEAD`, whose body is taken off.
        headers.insert(header::CONTENT_LENGTH, HeaderValue::from(version.len));
        let mut response = (headers, Body::new(FileBody::new(file, version.len))).into_response();
        let name = found.strip_prefix(root.path()).unwrap_or(found).to_owned();
        response.extensions_mut().insert(FromFile { name, len: version.len });
        Some(response)
    }

    /// The kept copy of `version`, made now if there is none: `Some(None)` when gzip saves nothing.
    async fn copy(&self, root: &BuildRoot, version: &Version) -> Option<Option<Bytes>> {
        if let Some(kept) = self.kept(version) {
            return Some(kept);
        }
        let _making = self.making.acquire().await.ok()?;
        // Made by a request before this one while it waited its turn.
        if let Some(kept) = self.kept(version) {
            return Some(kept);
        }
        let bytes = root.read(&version.path, usize::try_from(version.len).ok()?).await?;
        let made = tokio::task::spawn_blocking(move || {
            let mut encoder = GzEncoder::new(Vec::with_capacity(bytes.len() / 3), Compression::default());
            encoder.write_all(&bytes).ok()?;
            let gzipped = encoder.finish().ok()?;
            Some((gzipped.len() < bytes.len()).then(|| Bytes::from(gzipped)))
        })
        .await
        .ok()
        .flatten()?;
        self.kept.lock().unwrap_or_else(PoisonError::into_inner).keep(version.clone(), made.clone());
        Some(made)
    }

    fn kept(&self, version: &Version) -> Option<Option<Bytes>> {
        self.kept.lock().unwrap_or_else(PoisonError::into_inner).copies.get(version).cloned()
    }
}

/// Text, and the formats that compress like text; never images, video, fonts or archives already compressed.
fn worth_compressing(kind: &str) -> bool {
    let kind = kind.split(';').next().unwrap_or_default().trim();
    kind.starts_with("text/")
        || matches!(
            kind,
            "application/json"
                | "application/javascript"
                | "application/xml"
                | "application/manifest+json"
                | "application/wasm"
                | "image/svg+xml"
                | "image/x-icon"
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn version(name: &str) -> Version {
        Version { path: PathBuf::from(name), len: 1, written: 0 }
    }

    #[test]
    fn compresses_text_and_never_what_is_compressed_already() {
        for kind in
            ["text/html; charset=utf-8", "text/css", "application/json", "image/svg+xml", "application/wasm"]
        {
            assert!(worth_compressing(kind), "{kind}");
        }
        for kind in ["image/png", "image/webp", "font/woff2", "application/zip", "application/octet-stream"] {
            assert!(!worth_compressing(kind), "{kind}");
        }
    }

    #[test]
    fn lets_the_oldest_copies_go_past_what_may_be_kept() {
        let mut kept = Kept::default();
        let half = Bytes::from(vec![0u8; KEPT / 2 - 1_000]);
        kept.keep(version("a"), Some(half.clone()));
        kept.keep(version("b"), None);
        kept.keep(version("c"), Some(half.clone()));
        assert_eq!(kept.copies.len(), 3, "all of them fit");
        let last = Bytes::from(vec![0u8; 2_000]);
        kept.keep(version("d"), Some(last.clone()));
        assert!(!kept.copies.contains_key(&version("a")), "the oldest went");
        let held = [(version("b"), None), (version("c"), Some(half)), (version("d"), Some(last))];
        assert_eq!(kept.bytes, held.iter().map(|(name, copy)| takes(name, copy.as_ref())).sum::<usize>());
        assert_eq!((kept.copies.len(), kept.order.len()), (3, 3));
    }

    #[test]
    fn a_file_not_worth_a_copy_is_forgotten_in_its_turn_too() {
        let mut kept = Kept::default();
        let nearly_all = Bytes::from(vec![0u8; KEPT - 10_000]);
        kept.keep(version("first"), Some(nearly_all.clone()));
        for n in 0..100 {
            kept.keep(version(&format!("{n}")), None);
        }
        assert!(!kept.copies.contains_key(&version("first")), "a hundred names take the room a copy had");
        kept.keep(version("last"), Some(nearly_all));
        assert!(!kept.copies.contains_key(&version("0")) && kept.copies.contains_key(&version("99")));
        assert_eq!(kept.copies.len(), kept.order.len());
        assert!(kept.bytes <= KEPT);
    }

    #[test]
    fn a_copy_made_twice_at_once_counts_once() {
        let mut kept = Kept::default();
        for _ in 0..2 {
            kept.keep(version("a"), Some(Bytes::from_static(b"copy")));
        }
        assert_eq!(
            (kept.bytes, kept.order.len()),
            (takes(&version("a"), Some(&Bytes::from_static(b"copy"))), 1)
        );
    }
}
