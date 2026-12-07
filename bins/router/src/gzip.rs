//! A build's files as Vercel sends them: text worth compressing gzipped for a browser that takes it (once per
//! file as it is on disk, and kept), an `ETag`, `304` for a file the browser already has, and revalidated on
//! every visit (`public, max-age=0, must-revalidate`) unless the deploy's own headers say otherwise.

use std::collections::{HashMap, VecDeque};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use flate2::Compression;
use flate2::write::GzEncoder;
use weft_domain::negotiation::{file_tag, has_already, takes_encoding};

use crate::files;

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

/// Gzipped copies of the files sent so far, newest last; `None` where gzip saved nothing.
#[derive(Default)]
pub(crate) struct Gzipped(Mutex<Kept>);

#[derive(Default)]
struct Kept {
    copies: HashMap<Version, Option<Arc<Vec<u8>>>>,
    order: VecDeque<Version>,
    bytes: usize,
}

impl Kept {
    fn keep(&mut self, version: Version, copy: Option<Arc<Vec<u8>>>) {
        let len = copy.as_ref().map_or(0, |copy| copy.len());
        if self.copies.insert(version.clone(), copy).is_none() {
            self.order.push_back(version);
        }
        self.bytes += len;
        while self.bytes > KEPT {
            let Some(oldest) = self.order.pop_front() else { break };
            let freed = self.copies.remove(&oldest).flatten().map_or(0, |copy| copy.len());
            self.bytes = self.bytes.saturating_sub(freed);
        }
    }
}

impl Gzipped {
    /// The file at `found`, a build's file under `root`, of type `kind`, as the request's headers (`asked`) take it;
    /// `None` if it cannot be read, or if what is opened is not the build's own (`files::open_within`).
    pub(crate) async fn file(
        &self,
        root: &Path,
        found: &Path,
        kind: &str,
        asked: &HeaderMap,
    ) -> Option<Response> {
        let (opened_root, opened) = (root.to_owned(), found.to_owned());
        let meta =
            tokio::task::spawn_blocking(move || files::open_within(&opened_root, &opened)).await.ok()??.1;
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
            return Some((headers, copy.as_ref().clone()).into_response());
        }
        let bytes = files::read_within(root, found).await?;
        Some((headers, bytes).into_response())
    }

    /// The kept copy of `version`, made now if there is none: `Some(None)` when gzip saves nothing.
    async fn copy(&self, root: &Path, version: &Version) -> Option<Option<Arc<Vec<u8>>>> {
        if let Some(kept) = self.0.lock().unwrap_or_else(PoisonError::into_inner).copies.get(version) {
            return Some(kept.clone());
        }
        let bytes = files::read_within(root, &version.path).await?;
        let made = tokio::task::spawn_blocking(move || {
            let mut encoder = GzEncoder::new(Vec::with_capacity(bytes.len() / 3), Compression::default());
            encoder.write_all(&bytes).ok()?;
            let gzipped = encoder.finish().ok()?;
            Some((gzipped.len() < bytes.len()).then(|| Arc::new(gzipped)))
        })
        .await
        .ok()
        .flatten()?;
        self.0.lock().unwrap_or_else(PoisonError::into_inner).keep(version.clone(), made.clone());
        Some(made)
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
        let half = Arc::new(vec![0u8; KEPT / 2]);
        kept.keep(version("a"), Some(Arc::clone(&half)));
        kept.keep(version("b"), None);
        kept.keep(version("c"), Some(Arc::clone(&half)));
        assert_eq!((kept.copies.len(), kept.bytes), (3, KEPT));
        kept.keep(version("d"), Some(Arc::new(vec![0u8; 1])));
        assert!(!kept.copies.contains_key(&version("a")), "the oldest went");
        assert!(kept.copies.contains_key(&version("d")) && kept.bytes == KEPT / 2 + 1);
    }
}
