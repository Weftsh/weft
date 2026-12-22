//! Image and ISR caches in the team's bucket (decision 0106). Once a minute, on a thread of its own, the agent sends
//! what changed in the caches of each app built on this server to the team's bucket: the router's optimised images
//! (`<data>/image-cache/<project>/<revision>`) under `image-cache/`, the answers it keeps of a build output's
//! prerendered functions (`<data>/page-cache/<project>/<revision>`, decision 0148) under `isr/`, and those Next.js keeps under its build's `.next`
//! (its optimised images under `image-cache/`; its fetch cache and the pages it rendered again under `isr/`), of
//! which only files changed since its build was kept here. A server that takes a revision's build from the bucket
//! puts its caches back before the app starts, each file as it was, so a page rendered again on one server is the
//! page the next serves, no fresher and no staler. Without a bucket nothing changes: caches stay on the server.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use weft_contracts::{RouteMove, Upstreams};
use weft_domain::DeploySpec;
use weft_domain::kept::CacheArea;

use crate::caches_files::millis;
use crate::caches_keep::{self, Known, MOST_BYTES, MOST_FILES, Place, Sent};
use crate::sealed::TeamBucket;
use crate::shelf::line;
use crate::{Agent, keeping};

const MINUTE_MS: u64 = 60_000;

/// Next.js's caches in its build: its optimised images, its fetch cache, and the pages it renders again.
const NEXT: [(CacheArea, &str, &str); 4] = [
    (CacheArea::Images, "next", ".next/cache/images"),
    (CacheArea::Pages, "fetch-cache", ".next/cache/fetch-cache"),
    (CacheArea::Pages, "app", ".next/server/app"),
    (CacheArea::Pages, "pages", ".next/server/pages"),
];

/// What the caches of the apps built here sent to the bucket, and when.
#[derive(Debug, Default)]
pub(crate) struct Caches {
    /// Set while a pass runs: the next waits for it.
    busy: Arc<AtomicBool>,
    /// When the last pass started, by the agent's clock.
    last: Mutex<Option<u64>>,
    /// Each revision's, by `<project>/<revision>`.
    revisions: Arc<Mutex<BTreeMap<String, Watched>>>,
    /// What was put back of each revision since the last pass began, for it to count as had here. Apart from
    /// `revisions`, so a build never waits on a pass that is sending.
    took: Arc<Mutex<BTreeMap<String, BTreeSet<String>>>>,
}

/// One revision's caches, as this server knows the bucket keeps them, and what its log was told.
#[derive(Debug, Default)]
struct Watched {
    known: Known,
    told: bool,
    failing: bool,
    over: bool,
}

impl Watched {
    /// What the revision's log hears of a pass: the first that sent anything, the first that failed after one that
    /// did not, and the first that left files out.
    fn say(&mut self, outcome: Result<Sent, String>) -> Vec<String> {
        let mut said = Vec::new();
        match outcome {
            Ok(sent) => {
                self.failing = false;
                if sent.files > 0 && !self.told {
                    self.told = true;
                    said.push("keeps its cached images and pages in the team's bucket, for any server that takes it".to_owned());
                }
                if sent.over && !self.over {
                    self.over = true;
                    let most = MOST_BYTES / 1024 / 1024;
                    said.push(format!("its caches outgrew what the team's bucket keeps of them ({MOST_FILES} files, {most} MB): the rest stay on this server"));
                }
            }
            Err(reason) if !self.failing => {
                self.failing = true;
                said.push(format!(
                    "could not keep its caches in the team's bucket, trying again in a minute: {reason}"
                ));
            }
            Err(_) => {}
        }
        said
    }
}

/// Clears `busy` when the pass that set it ends, however it ends.
struct Busy(Arc<AtomicBool>);

impl Drop for Busy {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

impl Caches {
    /// Starts a pass at `now` if a minute has gone by since the last began and none is running.
    fn start(&self, now: u64) -> Option<Busy> {
        let mut last = self.last.lock().unwrap_or_else(PoisonError::into_inner);
        if last.is_some_and(|at| now.saturating_sub(at) < MINUTE_MS) {
            return None;
        }
        self.busy.compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire).ok()?;
        *last = Some(now);
        Some(Busy(Arc::clone(&self.busy)))
    }
}

impl Agent {
    /// Once a minute, on a thread of its own, sends what changed in the caches of the routed apps built here to the
    /// team's bucket, when one is connected.
    pub(crate) fn ship_caches(&self) {
        let Some(table) = self.last_routes() else { return };
        let Some(busy) = self.caches.start(self.apps.now().as_millis()) else { return };
        let Some(bucket) = self.bucket() else { return };
        // Not an app that moved off this server, whose caches are the next one's to keep now.
        let routed: BTreeSet<(String, String)> = table
            .every_route()
            .filter(|r| !matches!(r.moving, Some(RouteMove::Forwarding { .. })))
            .map(|r| (r.project.clone(), r.revision.clone()))
            .collect();
        let (data_dir, notes) = (self.config.data_dir.clone(), self.apps.notes());
        let (revisions, took) = (Arc::clone(&self.caches.revisions), Arc::clone(&self.caches.took));
        std::thread::spawn(move || {
            let _busy = busy;
            let mut revisions = revisions.lock().unwrap_or_else(PoisonError::into_inner);
            let took = std::mem::take(&mut *took.lock().unwrap_or_else(PoisonError::into_inner));
            for (key, names) in took {
                revisions.entry(key).or_default().known.took(names);
            }
            let keys: BTreeSet<String> = routed.iter().map(|(p, r)| Upstreams::key(p, r)).collect();
            revisions.retain(|key, _| keys.contains(key));
            let mut anew = false;
            for (project, revision) in &routed {
                let watched = revisions.entry(Upstreams::key(project, revision)).or_default();
                let said = ship(&bucket, &data_dir, (project, revision), watched, &mut anew);
                let mut notes = notes.lock().unwrap_or_else(PoisonError::into_inner);
                notes.extend(said.iter().map(|text| line(project, revision, text)));
            }
        });
    }

    /// Puts back what the team's bucket keeps of the revision's caches, into its build just taken from the bucket,
    /// before its processes start.
    pub(crate) fn put_back_caches(&self, project: &str, revision: &str, spec: &DeploySpec) {
        let Some(bucket) = self.bucket() else { return };
        let places = places(&self.config.data_dir, (project, revision), Some(spec), None);
        let outcome = caches_keep::put_back(&bucket, (project, revision), &places);
        if let Ok(done) = &outcome {
            let mut took = self.caches.took.lock().unwrap_or_else(PoisonError::into_inner);
            took.entry(Upstreams::key(project, revision)).or_default().extend(done.names.iter().cloned());
        }
        let text = match outcome {
            Ok(done) if done.failed > 0 => {
                let why = done.reason.unwrap_or_default();
                format!(
                    "took {} of its cached files from the team's bucket; {} could not be: {why}",
                    done.files, done.failed
                )
            }
            Ok(done) if done.files > 0 => {
                format!(
                    "took its caches from the team's bucket: {} {}",
                    done.files,
                    if done.files == 1 { "file" } else { "files" }
                )
            }
            Ok(done) => match done.unsealed {
                Some(why) => without(why),
                None => return,
            },
            Err(reason) => without(&reason),
        };
        self.note(project, revision, &text);
    }
}

/// One revision's turn of a pass: sends what changed in its caches, and has its build sent again where the bucket's copy
/// is not sealed as it would be now, whatever became of the caches. Returns what its log hears.
fn ship(
    bucket: &TeamBucket,
    data_dir: &Path,
    (project, revision): (&str, &str),
    watched: &mut Watched,
    anew: &mut bool,
) -> Vec<String> {
    let places = built_here(data_dir, project, revision);
    if places.is_empty() {
        return Vec::new();
    }
    let outcome = caches_keep::keep(bucket, (project, revision), &places, &mut watched.known);
    // One a minute: each is packed whole.
    *anew = *anew || keeping::seal_anew(bucket, data_dir, project, revision);
    watched.say(outcome)
}

fn without(why: &str) -> String {
    format!("could not take its caches from the team's bucket, so it starts without them: {why}")
}

/// The caches of a revision built here: none when it has no build here.
fn built_here(data_dir: &Path, project: &str, revision: &str) -> Vec<Place> {
    let kept = data_dir.join("builds").join(project).join(format!("{revision}.deploy.json"));
    let Ok(since) = std::fs::metadata(&kept).and_then(|file| file.modified()) else { return Vec::new() };
    let spec = std::fs::read(&kept).ok().and_then(|json| serde_json::from_slice::<DeploySpec>(&json).ok());
    places(data_dir, (project, revision), spec.as_ref(), Some(millis(Some(since))))
}

/// Where a revision's caches are on this server: the router's optimised images and kept pages, and Next.js's caches
/// in its build (at its root directory), which an app from a Dockerfile has none of.
pub(crate) fn places(
    data_dir: &Path,
    (project, revision): (&str, &str),
    spec: Option<&DeploySpec>,
    since: Option<u64>,
) -> Vec<Place> {
    // What Weft made, with any link the operator's own path to it holds resolved: every file is read at a path below.
    let Ok(data) = data_dir.canonicalize() else { return Vec::new() };
    let images = Place {
        area: CacheArea::Images,
        name: "router",
        base: data.clone(),
        under: format!("image-cache/{project}/{revision}"),
        since: None,
    };
    // The answers it keeps of a build output's prerendered functions (decision 0148).
    let pages =
        Place { area: CacheArea::Pages, under: format!("page-cache/{project}/{revision}"), ..images.clone() };
    let router = vec![images, pages];
    let Some(spec) = spec.filter(|spec| spec.image.is_none()) else { return router };
    let Ok(root) = spec.root() else { return router };
    let app = root.map(|root| format!("{}/", root.as_str())).unwrap_or_default();
    let build = data.join("builds").join(project).join(revision);
    let next = NEXT.iter().map(|(area, name, folder)| Place {
        area: *area,
        name,
        base: build.clone(),
        under: format!("{app}{folder}"),
        since,
    });
    router.into_iter().chain(next).collect()
}

#[cfg(test)]
#[path = "caches_tests.rs"]
mod tests;
