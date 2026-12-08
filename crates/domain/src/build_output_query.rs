//! What a build output's routes do to the request on the way to a function. Each destination's query goes under
//! the request's, as SvelteKit's Vercel adapter names the page an ISR function renders
//! (`/blog/[slug]?__pathname=$1`), which its `allowQuery` keeps answers by: a parameter the request has keeps the
//! request's value, and one an earlier destination added keeps that one's. A merge compares names as they are
//! written. Each matching route's transforms (decision 0149) change the query and the function's path as the walk
//! passes it, so SvelteKit's first route takes a visitor's own `__pathname` away before its ISR routes add theirs;
//! those of the headers go to the router, in order.

use super::{OutputOutcome, OutputResolution, Walk};
use crate::{Seen, Transform, TransformScope, merge_query};

/// What the walk has done to the request so far, and what the routes' conditions see of it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct Changes {
    pub(super) query: Option<String>,
    pub(super) path: Option<String>,
    pub(super) transforms: Vec<Transform>,
    pub(super) seen: Seen,
}

impl Changes {
    /// Applies a matching route's transforms: the query's and the path's now, the headers' kept for the router, and
    /// the request's headers to what later routes' conditions see.
    pub(super) fn transform(&mut self, transforms: Vec<Transform>) {
        for transform in transforms {
            match transform.scope {
                TransformScope::RequestQuery => self.query = transform.query(self.query.as_deref()),
                TransformScope::RequestPath => self.path = transform.path(self.path.take()),
                TransformScope::RequestHeaders => {
                    transform.headers(&mut self.seen.headers);
                    self.transforms.push(transform);
                }
                TransformScope::ResponseHeaders => self.transforms.push(transform),
            }
        }
    }
}

impl Walk {
    /// Takes `dest`'s query, under what the walk already has.
    pub(super) fn add_query(&mut self, dest: &str) {
        if let Some((_, query)) = dest.split_once('?').filter(|(_, query)| !query.is_empty()) {
            self.changes.query = merge_query(Some(query), self.changes.query.as_deref());
        }
    }

    /// The transforms of the request's headers gathered so far, which the router applies before it calls the
    /// middleware: what is taken is not applied again.
    pub fn take_request_transforms(&mut self) -> Vec<Transform> {
        let transforms = std::mem::take(&mut self.changes.transforms);
        let (taken, kept) = transforms.into_iter().partition(|t| t.scope == TransformScope::RequestHeaders);
        self.changes.transforms = kept;
        taken
    }

    /// The request's headers as the middleware left them, for the routes after it to read: its own request headers
    /// among them.
    pub fn seen_again(&mut self, headers: Vec<(String, String)>) {
        self.changes.seen.headers = headers;
    }

    /// The transforms of the response's headers gathered so far, for an answer the middleware gave itself.
    #[must_use]
    pub fn response_transforms(&self) -> Vec<Transform> {
        let response = |t: &&Transform| t.scope == TransformScope::ResponseHeaders;
        self.changes.transforms.iter().filter(response).cloned().collect()
    }

    /// Where the walk ends: `outcome`, with the headers and the changes to the request it gathered.
    pub(super) fn resolved(self, outcome: OutputOutcome) -> OutputResolution {
        let Changes { query, path, transforms, .. } = self.changes;
        OutputResolution { outcome, headers: self.headers, query, path, transforms }
    }
}

#[cfg(test)]
#[path = "build_output_query_tests.rs"]
mod tests;
