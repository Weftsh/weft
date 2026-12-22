//! Pruning buildah's stores: every build of a project moves the project's tag to the image it made, and the image
//! the tag named before stays in the store with no name, with its layers, until something removes it. So does the
//! working container of a build that was stopped (timed out, or the agent killed). Left alone, those fill the
//! server's disk one build at a time.
//!
//! `buildah rmi --prune` removes only the images with no name that no named image is built on and no container
//! uses: the earlier builds of each project go, and the layers its next build reuses (the intermediate ones it
//! shares with its named image, those of its last build's earlier stages (`last_build`) and its base images, all named)
//! stay. `buildah prune --all` would remove the
//! base images too, and every build would pull them again.
//!
//! A store is pruned only while no build uses it, of this agent or another, and only when one has since it last was:
//! a server may hold a hundred. Its cache mounts go whole once they take more than a project's build cache may, and one
//! no build has used for a month goes whole itself. Where the disk is short (decision 0185), stores go whole until it
//! is not, the one unused longest first, and the base images only once none is left that may stand on them. What goes
//! whole is moved out of every build's way first (`Stores::set_aside`), so that a removal cut short leaves no half of it.

use std::cmp::Reverse;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

use weft_os::PrivateDir;

use super::Buildah;
use super::store::{Store, UNUSED_FOR};
use super::wall::Behind;

/// How long one prune command may take before it is stopped, with all it started.
const LIMIT: Duration = Duration::from_secs(300);

/// Where buildah kept what Weft built before each project had a store: the store it uses when it is told of none.
const SHARED_BEFORE: &str = ".local/share/containers/storage";

/// `bytes`, said to a person.
pub(crate) fn size(bytes: u64) -> String {
    if bytes >= 1 << 30 { format!("{} GB", bytes >> 30) } else { format!("{} MB", bytes >> 20) }
}

impl Buildah {
    /// Prunes the stores builds have used since they last were, and removes those none has used for a month.
    pub(crate) fn prune_stores(&self) {
        self.stores.left_aside().iter().for_each(|left| self.remove(left));
        self.name_left();
        for store in self.stores.all() {
            if store.unused_for().is_some_and(|unused| unused >= UNUSED_FOR) {
                self.remove_store(&store);
            } else if store.unpruned() {
                self.prune(&store);
            }
        }
        self.clear_base_images();
        self.remove_shared_store();
    }

    /// Removes stores whole, the one unused longest first, until there is `enough`: whether it removed any.
    pub(crate) fn remove_stores(&self, enough: &dyn Fn() -> bool) -> bool {
        let mut stores = self.stores.all();
        stores.sort_by_key(|store| Reverse(store.unused_for()));
        let mut removed = false;
        for store in stores {
            if enough() {
                return removed;
            }
            removed |= self.remove_store(&store);
        }
        let base = self.stores.base_images();
        if self.stores.all().is_empty() && base.dir().exists() && !enough() {
            removed |= self.remove_store(&base);
        }
        removed
    }

    /// Removes `store` whole when no build uses it: whether it did.
    fn remove_store(&self, store: &Store) -> bool {
        let Some(alone) = store.alone() else { return false };
        let Some(aside) = self.set_aside(store.dir()) else { return false };
        store.pruned(&alone);
        // The next build starts in a new one, and waits for none of this.
        drop(alone);
        self.remove(&aside);
        eprintln!("buildah: removed {}: the next build that needs it makes it again", store.dir().display());
        true
    }

    /// Removes the working containers a stopped build left in `store`, then the images with no name that nothing uses,
    /// when no build uses it. Between two of a build's steps, a layer it has made and not yet built on can be named by
    /// nothing and used by no container, and buildah would prune it ("image not known" at its next step). A failure is
    /// said and otherwise ignored: pruning never fails a build. Answers what of it is for the build's log.
    pub(crate) fn prune(&self, store: &Store) -> Option<String> {
        let alone = store.alone()?;
        for left in store.left_in_tmp() {
            self.remove(&left);
        }
        let dropped = self.drop_grown_caches(store);
        if let Some(left) = self.containers(store).filter(|left| !left.is_empty()) {
            let mut rm = self.command(store);
            rm.arg("rm").args(&left);
            match run(rm) {
                Ok((true, _)) => {
                    eprintln!("buildah: removed {} working container(s) a stopped build left", left.len());
                }
                Ok((false, why)) | Err(why) => eprintln!("buildah: working containers not removed: {why}"),
            }
        }
        // From an image it removes buildah goes on to the one that was made from: a base image, where that has no name,
        // which is not this store's to remove.
        self.name_left();
        let mut rmi = self.command(store);
        rmi.args(["rmi", "--prune"]);
        match run(rmi) {
            Ok((true, said)) => {
                let removed = said.lines().filter(|line| line.trim().len() == 64).count();
                if removed > 0 {
                    eprintln!("buildah: pruned {removed} image(s) earlier builds left unused");
                }
                store.pruned(&alone);
            }
            Ok((false, why)) | Err(why) => eprintln!("buildah: unused images not pruned: {why}"),
        }
        dropped
    }

    /// Removes `store`'s cache mounts once they take more than they may, as a build command's cache is dropped: what
    /// its steps keep there is theirs to make again.
    fn drop_grown_caches(&self, store: &Store) -> Option<String> {
        let mounts = store.cache_mounts();
        if mounts.is_empty() || self.size(&mounts) <= self.caches_hold {
            return None;
        }
        let aside: Vec<PathBuf> = mounts.iter().filter_map(|mount| self.set_aside(mount)).collect();
        if aside.is_empty() {
            return None;
        }
        aside.iter().for_each(|mount| self.remove(mount));
        let past = size(self.caches_hold);
        let said =
            format!("dropped the cache mounts, grown past {past}: the next build starts with them empty");
        eprintln!("buildah: {}: {said}", store.dir().display());
        Some(said)
    }

    /// What `paths` take of the disk, in bytes, whoever their files belong to; nothing where that cannot be read.
    fn size(&self, paths: &[PathBuf]) -> u64 {
        let (program, entry) = Behind::entry(super::is_root(), &self.program);
        let mut du = super::command_for(program);
        du.args(entry).args(["du", "-s", "--block-size=1", "--"]).args(paths);
        // Beside the sizes it may print what it could not read.
        let of = |line: &str| {
            let (bytes, path) = line.split_once('\t')?;
            paths.iter().any(|measured| measured.as_os_str() == path).then(|| bytes.parse::<u64>().ok())?
        };
        run(du).map_or(0, |(_, said)| said.lines().filter_map(of).sum())
    }

    /// The working containers in `store`; none where they cannot be listed.
    fn containers(&self, store: &Store) -> Option<Vec<String>> {
        let mut list = self.command(store);
        list.args(["containers", "--quiet", "--noheading"]);
        let (ok, said) = run(list).ok()?;
        ok.then(|| said.lines().map(str::trim).filter(|id| !id.is_empty()).map(str::to_owned).collect())
    }

    /// Removes the one store all of Weft's builds shared before 21 December 2026, once: only where it is in the
    /// agent's own data folder, as Weft's install has it, and so holds nothing anyone else made. The cache mounts of
    /// those builds are in the system's temporary folder, which clears itself of what is not used.
    fn remove_shared_store(&self) {
        let shared = std::env::var_os("HOME").map(|home| PathBuf::from(home).join(SHARED_BEFORE));
        let Some(shared) = shared.and_then(|path| path.canonicalize().ok()) else { return };
        if shared.starts_with(&self.data) {
            eprintln!("buildah: removing the image store every project's builds shared");
            self.remove(&shared);
        }
    }

    /// Takes `path` out of every build's way, for `remove` to be cut short in without harm: where it is now, or none,
    /// said why, when it stays.
    fn set_aside(&self, path: &Path) -> Option<PathBuf> {
        let moved = self.stores.set_aside(path);
        moved.inspect_err(|why| eprintln!("buildah: {} not removed: {why}", path.display())).ok()
    }

    /// Removes `path` and all in it. What a build's steps made belongs to users the agent's stands in for, whose files
    /// only root of the namespace buildah makes may remove.
    pub(crate) fn remove(&self, path: &Path) {
        if (self.removes)(path).is_ok() {
            return;
        }
        let (program, entry) = Behind::entry(super::is_root(), &self.program);
        let mut rm = super::command_for(program);
        rm.args(entry).args(["rm", "-rf", "--"]).arg(path);
        if let Ok((false, why)) | Err(why) = run(rm) {
            eprintln!("buildah: {} not removed: {why}", path.display());
        }
    }
}

/// Runs `command` within `LIMIT`, answering whether it succeeded and what it printed (both streams). Its output
/// goes to a file of its own, so a prune that removes a great many images never fills a pipe and waits on it.
pub(crate) fn run(command: Command) -> Result<(bool, String), String> {
    run_within(command, LIMIT)
}

fn run_within(mut command: Command, limit: Duration) -> Result<(bool, String), String> {
    let scratch = PrivateDir::new("weft-buildah-prune").map_err(|e| e.to_string())?;
    let said = scratch.join("said");
    let log = std::fs::File::create(&said).map_err(|e| e.to_string())?;
    let errors = log.try_clone().map_err(|e| e.to_string())?;
    // Stopped with all it started: buildah runs what it is asked to as a program of its own, which would go on in a
    // store another build has by then.
    command.stdin(Stdio::null()).stdout(log).stderr(errors);
    let status = weft_os::status_within(&mut command, limit).map_err(|e| e.to_string())?;
    let said = std::fs::read_to_string(&said).unwrap_or_default();
    Ok((status.success(), said.trim().to_owned()))
}

#[cfg(test)]
#[path = "prune_tests.rs"]
mod tests;
