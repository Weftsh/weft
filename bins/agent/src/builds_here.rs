//! The builds this server holds, which of them it uses, and deleting one: what the disk floor (`disk_floor`, decision
//! 0185) and the deletion of what is gone (`gone_builds`, decision 1000) share. One build is deleted at a time, and no
//! job begins to make one meanwhile, nor a command to run in a copy of one (`specs/tla/PreviewRemovalServer.tla`).

use std::collections::BTreeSet;
use std::path::Path;
use std::sync::{Mutex, MutexGuard, PoisonError, TryLockError};

use weft_contracts::Upstreams;
use weft_domain::{ProjectId, RevisionId};

use crate::Agent;

/// `lock` if nobody holds it now.
pub(crate) fn if_free<T>(lock: &Mutex<T>) -> Option<MutexGuard<'_, T>> {
    match lock.try_lock() {
        Ok(held) => Some(held),
        Err(TryLockError::Poisoned(poisoned)) => Some(poisoned.into_inner()),
        Err(TryLockError::WouldBlock) => None,
    }
}

impl Agent {
    /// Held while a build here is deleted, and as a job begins to make one or a command to run in a copy of one
    /// (`OneOff::begin`).
    pub(crate) fn deletion_turn(&self) -> MutexGuard<'_, ()> {
        self.deleting.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The builds this server uses, by `<project>/<revision>`: those the routing table it serves names, one it serves in
    /// place of another among them (`unbuilt`), those the control plane's own names, which may not be served yet
    /// (`not_yet`), those a process runs from, and the one a job makes. `None` without a
    /// table, or where the runtime cannot tell what runs: no build may go then.
    pub(crate) fn used_builds(&self) -> Option<BTreeSet<String>> {
        let (table, asked) = (self.last_routes()?, self.asked_routes()?);
        let mut used = self.apps.running_apps()?;
        let routed = table.every_route().chain(asked.every_route());
        used.extend(routed.map(|route| Upstreams::key(&route.project, &route.revision)));
        used.extend(self.apps.being_built());
        Some(used)
    }
}

/// Every build `data_dir` holds something of, by `<project>/<revision>`: its folder or any file beside it, so what is
/// left of one whose deletion was cut short is found again.
pub(crate) fn held(data_dir: &Path) -> BTreeSet<String> {
    let names = |dir: &Path| -> Vec<String> {
        let entries = std::fs::read_dir(dir).into_iter().flatten().flatten();
        entries.filter_map(|entry| entry.file_name().into_string().ok()).collect()
    };
    let builds = data_dir.join("builds");
    let projects = names(&builds).into_iter().filter(|project| ProjectId::parse(project).is_ok());
    projects
        .flat_map(|project| {
            let kept = names(&builds.join(&project)).into_iter();
            kept.filter_map(move |name| {
                let revision = name.split('.').next().filter(|id| RevisionId::parse(id).is_ok())?;
                Some(Upstreams::key(&project, revision))
            })
        })
        .collect()
}

/// Removes the spec of a build, so the agent reads the build as missing from then on. One that has none is no error.
pub(crate) fn remove_spec(data_dir: &Path, project: &str, revision: &str) -> std::io::Result<()> {
    let spec = data_dir.join("builds").join(project).join(format!("{revision}.deploy.json"));
    match std::fs::remove_file(spec) {
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

/// Removes a build: its spec first, then its folder, then what was kept beside it (`<revision>.env.json`, its variables,
/// its log and the rest).
pub(crate) fn remove_build(data_dir: &Path, project: &str, revision: &str) -> std::io::Result<()> {
    remove_spec(data_dir, project, revision)?;
    let builds = data_dir.join("builds").join(project);
    weft_folders::remove(&builds.join(revision))?;
    for file in std::fs::read_dir(&builds)?.flatten() {
        let name = file.file_name();
        let beside = name
            .to_str()
            .and_then(|name| name.strip_prefix(revision))
            .is_some_and(|rest| rest.starts_with('.'));
        if beside && file.file_type().is_ok_and(|kind| kind.is_file()) {
            std::fs::remove_file(file.path())?;
        }
    }
    Ok(())
}
