//! A project's build cache on this server, and in the team's bucket when one is connected (decision 0079).
//! Production's builds and previews' each keep theirs, under `<data>/cache/<project>/<kind>`. A build's cache is made
//! ready the first time the build asks for it, so a Dockerfile's build, which never does, touches none: it starts from
//! what this server kept, else what the bucket kept (`cache/<project>/<kind>.tar.gz`), else, for a preview, from a
//! copy of production's, else from nothing; its log says which. After a build that succeeded, a cache grown past
//! the limit (5 GB, as Vercel's) is dropped; otherwise, with a bucket, it is packed here, after the build is reported, and sent on a thread of
//! its own, so the next build waits for the packing and never for the upload.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock, PoisonError};

use weft_adapter_fs::FsBuildCache;
use weft_domain::ProjectId;
use weft_domain::build_cache::{BUILD_CACHE_LIMIT_BYTES, CacheKind, forced_cold};
use weft_domain::kept::KeptObject;
use weft_ports::{BuildCache, BuildCacheError};

use crate::Agent;
use crate::archive;
use crate::sealed::{Taken, TeamBucket};
use crate::shelf::line;
use crate::work::say;

/// One build's cache: where it is, where it may come from, and the build's log.
pub(crate) struct ProjectCache {
    project: String,
    kind: CacheKind,
    folder: PathBuf,
    forced: bool,
    bucket: Option<TeamBucket>,
    log: PathBuf,
    ready: OnceLock<Result<FsBuildCache, String>>,
}

impl std::fmt::Debug for ProjectCache {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ProjectCache").field("project", &self.project).field("kind", &self.kind).finish()
    }
}

impl Agent {
    /// The cache a build of `project` for production or a preview starts from and keeps.
    pub(crate) fn project_cache(
        &self,
        project: &str,
        production: bool,
        env: &BTreeMap<String, String>,
        log: &Path,
    ) -> ProjectCache {
        ProjectCache {
            project: project.to_owned(),
            kind: CacheKind::of(production),
            folder: self.config.data_dir.join("cache").join(project),
            forced: forced_cold(env),
            bucket: self.bucket(),
            log: log.to_path_buf(),
            ready: OnceLock::new(),
        }
    }

    /// After the build is reported: what it kept, packed here and sent to the team's bucket on a thread of its own.
    pub(crate) fn send_cache(&self, cache: &ProjectCache, revision: &str, job: &str) {
        let (Some(bucket), Some(Ok(kept))) = (cache.bucket.clone(), cache.ready.get()) else { return };
        let Some(object) = cache_of(&cache.project, cache.kind) else { return };
        let notes = self.apps.notes();
        let (project, revision, job) = (cache.project.clone(), revision.to_owned(), job.to_owned());
        let packed = cache.folder.join(format!(".{}.{revision}.tar.gz", cache.kind.name()));
        if let Err(error) = archive::pack_folder(kept.root(), &packed) {
            let text = format!("could not pack what this build keeps for the next one: {error}");
            notes.lock().unwrap_or_else(PoisonError::into_inner).push(line(&project, &revision, &text));
            let _ = std::fs::remove_file(&packed);
            return;
        }
        let keeping = Arc::clone(&self.keeping.one);
        std::thread::spawn(move || {
            let _one_at_a_time = keeping.lock().unwrap_or_else(PoisonError::into_inner);
            let sent = bucket.keep_file(&object, &packed, Some(&job));
            let _ = std::fs::remove_file(&packed);
            let text = match sent {
                Ok(()) => "kept what this build keeps for the next one in the team's bucket".to_owned(),
                Err(reason) => format!("could not keep this build's cache in the team's bucket: {reason}"),
            };
            notes.lock().unwrap_or_else(PoisonError::into_inner).push(line(&project, &revision, &text));
        });
    }
}

impl ProjectCache {
    fn ready(&self) -> &Result<FsBuildCache, String> {
        self.ready.get_or_init(|| {
            let ready = self.prepare();
            if let Err(why) = &ready {
                say(
                    &self.log,
                    &format!("could not ready the build cache, so the build starts from nothing: {why}"),
                );
            }
            ready
        })
    }

    /// The cache made ready, from what was kept where, said in the build's log.
    fn prepare(&self) -> Result<FsBuildCache, String> {
        let open =
            |kind: CacheKind| FsBuildCache::new(self.folder.join(kind.name())).map_err(|e| e.to_string());
        let cache = open(self.kind)?;
        let started = if self.forced {
            cache.clear().map_err(|e| e.to_string())?;
            "nothing, as VERCEL_FORCE_NO_BUILD_CACHE says".to_owned()
        } else if cache.holds_anything() {
            format!("what {} kept on this server", self.kind.last_build())
        } else if self.fetch(self.kind, &cache) {
            format!("what {} kept in the team's bucket", self.kind.last_build())
        } else if self.kind == CacheKind::Previews {
            let production = open(CacheKind::Production)?;
            if production.holds_anything() {
                cache.copy_from(&production).map_err(|e| e.to_string())?;
                "what production's last build kept on this server, as previews have kept nothing yet"
                    .to_owned()
            } else if self.fetch(CacheKind::Production, &cache) {
                "what production's last build kept in the team's bucket, as previews have kept nothing yet"
                    .to_owned()
            } else {
                "nothing: no build of this project has kept anything yet".to_owned()
            }
        } else {
            "nothing: no build of this project has kept anything yet".to_owned()
        };
        say(&self.log, &format!("started from {started}"));
        // A copy or an unpacking replaces the folder: make sure both parts are there.
        open(self.kind)
    }

    /// Unpacks into `cache` what the team's bucket kept for `kind`, as the control plane sealed it: whether there was
    /// something to unpack.
    fn fetch(&self, kind: CacheKind, cache: &FsBuildCache) -> bool {
        let (Some(bucket), Some(object)) = (&self.bucket, cache_of(&self.project, kind)) else {
            return false;
        };
        let fetched = match bucket.take_file(&object, archive::beside(cache.root(), "fetched.tar.gz")) {
            Ok(Taken::Nothing) => return false,
            Ok(Taken::Sealed(archive)) => archive.unpack_folder(cache.root()).map_err(|e| e.to_string()),
            Ok(Taken::Unsealed(why)) => Err(why.to_owned()),
            Err(why) => Err(why),
        };
        fetched
            .inspect_err(|why| {
                say(&self.log, &format!("could not take the build cache from the team's bucket: {why}"));
            })
            .is_ok()
    }

    /// After the build succeeded: a cache grown past the limit is dropped, for the next build to start afresh.
    pub(crate) fn settle(&self) {
        self.settle_within(BUILD_CACHE_LIMIT_BYTES);
    }

    fn settle_within(&self, limit: u64) {
        let Some(Ok(cache)) = self.ready.get() else { return };
        if cache.size().is_ok_and(|size| size > limit) {
            let past =
                if limit >= 1 << 30 { format!("{} GB", limit >> 30) } else { format!("{} MB", limit >> 20) };
            let note = cache.clear().map_or_else(
                |e| format!("could not drop the build cache, grown past {past}: {e}"),
                |()| {
                    format!("dropped the build cache, grown past {past}: the next build starts from nothing")
                },
            );
            say(&self.log, &note);
        }
    }
}

impl BuildCache for ProjectCache {
    fn home(&self) -> PathBuf {
        match self.ready() {
            Ok(cache) => cache.home(),
            Err(_) => self.folder.join(self.kind.name()).join("home"),
        }
    }

    fn restore(&self, checkout: &Path, path: &str) -> Result<bool, BuildCacheError> {
        self.ready().as_ref().map_err(|why| BuildCacheError::Io(why.clone()))?.restore(checkout, path)
    }

    fn keep(&self, checkout: &Path, path: &str) -> Result<(), BuildCacheError> {
        self.ready().as_ref().map_err(|why| BuildCacheError::Io(why.clone()))?.keep(checkout, path)
    }
}

/// A project's cache of `kind`, as the team's bucket keeps it.
fn cache_of(project: &str, kind: CacheKind) -> Option<KeptObject> {
    Some(KeptObject::BuildCache { project: ProjectId::parse(project).ok()?, kind })
}

#[cfg(test)]
#[path = "build_cache_tests.rs"]
mod tests;
