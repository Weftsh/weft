//! Pruning buildah's stores: every build of a project moves the project's tag to the image it made, and the image
//! the tag named before stays in the store with no name, with its layers, until something removes it. So does the
//! working container of a build that was stopped (timed out, or the agent killed). Left alone, those fill the
//! server's disk one build at a time.
//!
//! `buildah rmi --prune` removes only the images with no name that no named image is built on and no container
//! uses: the earlier builds of each project go, and the layers its next build reuses (the intermediate ones it
//! shares with its named image, and its base images, which are named) stay. `buildah prune --all` would remove the
//! base images too, and every build would pull them again.
//!
//! A store is pruned only while no build uses it, of this agent or another, and only when one has since it last was:
//! a server may hold a hundred. One no build has used for a month goes whole, its cache mounts with it. So does a base
//! image's, once no project's store reads it, or sooner where the disk is short.

use std::cmp::Reverse;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use weft_os::PrivateDir;

use super::Buildah;
use super::build::read_file;
use super::index::Index;
use super::store::{Held, Store, UNUSED_FOR};
use super::wall::Behind;

/// How long one prune command may take before it is stopped.
const LIMIT: Duration = Duration::from_secs(300);

/// Where buildah kept what Weft built before each project had a store: the store it uses when it is told of none.
const SHARED_BEFORE: &str = ".local/share/containers/storage";

impl Buildah {
    /// Prunes the stores builds have used since they last were, and removes those none has used for a month.
    pub(crate) fn prune_stores(&self) {
        let unused = |store: &Store| store.unused_for().is_some_and(|unused| unused >= UNUSED_FOR);
        for store in self.stores.all() {
            if unused(&store) {
                if let Some(alone) = store.alone() {
                    self.remove_store(&store, alone);
                }
            } else if store.unpruned() {
                self.prune(&store);
            }
        }
        // After the projects', which may have been the last to read one.
        for base in self.stores.bases() {
            if !(unused(&base) && self.remove_base(&base)) && base.unpruned() {
                self.clear_base(&base);
            }
        }
        self.stores.left_aside().iter().for_each(|left| self.remove(left));
        self.remove_shared_store();
    }

    /// Removes base images that no project's store reads, the one unused longest first, until there is `enough` room:
    /// whether it removed any.
    pub(crate) fn remove_unread_bases(&self, enough: &dyn Fn() -> bool) -> bool {
        let mut bases = self.stores.bases();
        bases.sort_by_key(|base| Reverse(base.unused_for()));
        bases.iter().filter(|base| !enough() && self.remove_base(base)).count() > 0
    }

    /// Removes `base`, the store of a base image, unless a build uses it or a project's store reads it: whether it did.
    /// Which do is looked at while it is had alone: a build notes that its project's store reads one before it lets go.
    fn remove_base(&self, base: &Store) -> bool {
        let Some(alone) = base.alone() else { return false };
        !self.stores.all().iter().any(|store| store.reads(base)) && self.remove_store(base, alone)
    }

    /// Removes `store` whole, had `alone`: whether it did.
    fn remove_store(&self, store: &Store, alone: Held) -> bool {
        let aside = match self.stores.set_aside(store.dir()) {
            Ok(aside) => aside,
            Err(why) => {
                eprintln!("buildah: {} not removed: {why}", store.dir().display());
                return false;
            }
        };
        store.pruned(&alone);
        // The next build starts in a new one, and waits for none of this.
        drop(alone);
        self.remove(&aside);
        eprintln!("buildah: removed {}, which no build used", store.dir().display());
        true
    }

    /// Removes the working containers a stopped build left in `store`, then the images with no name that nothing uses,
    /// when no build uses it. Between two of a build's steps, a layer it has made and not yet built on can be named by
    /// nothing and used by no container, and buildah would prune it ("image not known" at its next step). A failure is
    /// said and otherwise ignored: pruning never fails a build.
    pub(crate) fn prune(&self, store: &Store) {
        let Some(alone) = store.alone() else { return };
        for left in store.left_in_tmp() {
            self.remove(&left);
        }
        let containers = self.containers(store);
        let mut none_left = containers.as_ref().is_some_and(Vec::is_empty);
        if let Some(left) = containers.filter(|left| !left.is_empty()) {
            let rm: Vec<String> = [vec!["rm".to_owned()], left.clone()].concat();
            match self.ask(store, &rm) {
                Ok((true, _)) => {
                    eprintln!("buildah: removed {} working container(s) a stopped build left", left.len());
                    none_left = true;
                }
                Ok((false, why)) | Err(why) => eprintln!("buildah: working containers not removed: {why}"),
            }
        }
        match self.ask(store, &["rmi", "--prune"]) {
            Ok((true, said)) => {
                let removed = said.lines().filter(|line| line.trim().len() == 64).count();
                if removed > 0 {
                    eprintln!("buildah: pruned {removed} image(s) earlier builds left unused");
                }
                store.pruned(&alone);
                if none_left {
                    leave_bases(store, &alone);
                }
            }
            Ok((false, why)) | Err(why) => eprintln!("buildah: unused images not pruned: {why}"),
        }
    }

    /// The working containers in `store`; none where they cannot be listed.
    fn containers(&self, store: &Store) -> Option<Vec<String>> {
        let (ok, said) = self.ask(store, &["containers", "--quiet", "--noheading"]).ok()?;
        ok.then(|| said.lines().map(str::trim).filter(|id| !id.is_empty()).map(str::to_owned).collect())
    }

    /// Removes what pulls stopped under way left in `base`, and all of it where no image was ever pulled by its name; an
    /// image stays, for the next build of any project.
    fn clear_base(&self, base: &Store) {
        let Some(alone) = base.alone() else { return };
        if base.pulled().exists() {
            base.left_in_tmp().iter().for_each(|left| self.remove(left));
            base.pruned(&alone);
        } else {
            self.remove_store(base, alone);
        }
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

    /// Removes `path` and all in it. What a build's steps made belongs to users the agent's stands in for, whose files
    /// only root of the namespace buildah makes may remove.
    fn remove(&self, path: &Path) {
        if std::fs::remove_dir_all(path).is_ok() {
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

/// Has `store`, just pruned, leave the base images nothing in it is made from any more, so that a build is given those its
/// Dockerfile names, those what it may start from needs, and no other. All stay where that cannot be told.
fn leave_bases(store: &Store, alone: &Held) {
    let Some(needs) = Index::of(store).map(|index| index.stands_on()) else { return };
    for base in store.bases() {
        // Two base images may hold the same layer: which of the two one here was made on is not told, and both stay.
        let unneeded = |held: Index| !needs.iter().any(|layer| held.layers.contains_key(layer));
        if Index::of(&base).is_some_and(unneeded) {
            store.leaves(&base, alone);
        }
    }
}

/// Runs `command` within `LIMIT`, answering whether it succeeded, and what it said where it did and why not where it did
/// not. Its output goes to files of its own, so a prune that removes a great many images never fills a pipe and waits
/// on it.
pub(crate) fn run(mut command: Command) -> Result<(bool, String), String> {
    let scratch = PrivateDir::new("weft-buildah-prune").map_err(|e| e.to_string())?;
    let (said, errors) = (scratch.join("said"), scratch.join("errors"));
    let file = |path: &Path| std::fs::File::create(path).map_err(|e| e.to_string());
    command.stdin(Stdio::null()).stdout(file(&said)?).stderr(file(&errors)?);
    let mut child = command.spawn().map_err(|e| e.to_string())?;
    let started = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if started.elapsed() >= LIMIT => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!("took longer than {} seconds", LIMIT.as_secs()));
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(50)),
            Err(e) => return Err(e.to_string()),
        }
    };
    let printed = if status.success() { said } else { errors };
    let printed = read_file(&printed).map_err(|why| format!("what it printed{why}"))?;
    Ok((status.success(), String::from_utf8_lossy(&printed).trim().to_owned()))
}
