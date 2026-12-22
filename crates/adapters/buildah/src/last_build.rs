//! What a project's last build used, kept for its next one (decision 0192).
//!
//! The image a build makes has a name, so its layers stay. Those of a Dockerfile's earlier stages have none, and
//! nothing named is made from them: pruned after each build, a first stage that installs an app's dependencies ran
//! again at every deploy. So the images a build used that its own is not made from are given names of Weft's, and what
//! an earlier build used and the last did not loses its name, and goes when the store is pruned.
//!
//! Which they are buildah says in the build's log, step by step (`--> 1c2d3e4f5a6b`), and nowhere else: its index does
//! not tell a layer the last build found there from one no build has asked for in weeks. A step can print such a line
//! too, but only an image this store holds is taken for one, so what it can have kept is its own project's, and no more
//! than may be kept anyway. Were buildah to say it otherwise one day, nothing would be kept, as before.

use std::collections::BTreeSet;
use std::fs::File;
use std::io::{BufRead, BufReader, Seek, SeekFrom};
use std::path::Path;

use super::Buildah;
use super::index::{Image, Index};
use super::prune::{run, size};
use super::run::Outcome;
use super::store::Store;

/// What the kept images are called, with a number: those of the last build that succeeded, and those of one that failed
/// since, whose steps before the one that failed are as good.
const KEPT: &str = "localhost/weft-kept:";
const BUILT: &str = "built-";
const FAILED: &str = "failed-";

/// How many are given a name, each by a program started: a Dockerfile of more stages than anyone writes by hand.
const MOST: usize = 20;

/// How much of a line's end says which image it names: `--> Using cache ` and an id.
const LINE_END: usize = 96;

impl Buildah {
    /// Keeps what the build that went as `outcome` used, while the store is still held for that build. Answers what of
    /// it is for the build's log.
    pub(crate) fn keep_what_it_used(
        &self,
        store: &Store,
        tag: &str,
        outcome: &Outcome,
        log: &Path,
    ) -> Option<String> {
        let index = Index::of(store)?;
        let used = used(log, outcome.start, &index);
        let last = Last::of(&index, &used, outcome.succeeded, self.stages_hold);
        let kind = if outcome.succeeded { BUILT } else { FAILED };
        let names: Vec<String> = (0..last.keeps.len()).map(|at| format!("{KEPT}{kind}{at}")).collect();
        for (image, name) in last.keeps.iter().zip(&names) {
            if !image.names.contains(name) {
                self.ask(store, "tag", [&image.id, name]);
            }
        }
        let theirs = index.images.iter().flat_map(|image| &image.names);
        let gone: Vec<&String> =
            theirs.filter(|name| !stays(name, outcome.succeeded) && !names.contains(name)).collect();
        if !gone.is_empty() {
            // buildah removes an image along with its last name, though one that stays be made from it: these names are
            // first given to one that keeps another.
            let holder =
                if outcome.succeeded { Some(tag) } else { last.keeps.first().map(|image| &*image.id) };
            if let Some(holder) = holder {
                self.ask(store, "tag", std::iter::once(holder).chain(gone.iter().map(|name| name.as_str())));
            }
            self.ask(store, "rmi", &gone);
        }
        (last.left > 0).then(|| {
            let (left, hold) = (last.left, size(self.stages_hold));
            let most = format!("at most {hold} of their layers are kept, of {MOST} stages");
            format!("{left} step(s) of earlier stages run again at the next build: {most}")
        })
    }

    fn ask(&self, store: &Store, what: &str, of: impl IntoIterator<Item = impl AsRef<std::ffi::OsStr>>) {
        let mut command = self.command(store);
        command.arg(what).args(of);
        if let Ok((false, why)) | Err(why) = run(command) {
            eprintln!(
                "buildah: {}: {what} failed, for what the last build used: {why}",
                store.dir().display()
            );
        }
    }
}

/// Whether what has `name` stays, whatever a build that `succeeded` or did not used.
fn stays(name: &str, succeeded: bool) -> bool {
    name.strip_prefix(KEPT).is_none_or(|kept| !succeeded && kept.starts_with(BUILT))
}

/// What is kept of a build.
struct Last<'a> {
    /// The images it used that nothing else it used, and nothing that stays anyway, is made from.
    keeps: Vec<&'a Image>,
    /// How many of its steps there was no room for.
    left: usize,
}

impl<'a> Last<'a> {
    /// Of a build that `used` these, in that order, as far as they take no more than `hold` bytes beside the project's
    /// image.
    fn of(index: &Index, used: &[&'a Image], succeeded: bool, hold: u64) -> Self {
        let made_of = |of: &dyn Fn(&str) -> bool| -> BTreeSet<String> {
            let named = index.images.iter().filter(|image| image.names.iter().any(|name| of(name)));
            named.flat_map(|image| index.made_of(image)).collect()
        };
        let own = made_of(&|name| !name.starts_with(KEPT));
        let mut held = made_of(&|name| stays(name, succeeded));
        let mut room = hold.saturating_sub(index.size(held.difference(&own)));
        let mut last = Self { keeps: Vec::new(), left: 0 };
        for image in used {
            let made_of = index.made_of(image);
            // A step that changes no file leaves the layer that was there, in an image of its own.
            if let Some(before) = last.keeps.last_mut().filter(|before| before.layer == image.layer) {
                *before = image;
            } else if image.layer.as_ref().is_some_and(|layer| !held.contains(layer)) {
                let takes = index.size(made_of.difference(&held));
                let above = |kept: &&Image| kept.layer.as_ref().is_some_and(|layer| made_of.contains(layer));
                if takes > room || last.keeps.iter().filter(|kept| !above(kept)).count() >= MOST {
                    last.left += 1;
                    continue;
                }
                room -= takes;
                last.keeps.retain(|kept| !above(kept));
                last.keeps.push(image);
                held.extend(made_of);
            }
        }
        last
    }
}

/// The images of `index` that `log` names from `start` on, each once, in the order they were first named.
fn used<'a>(log: &Path, start: u64, index: &'a Index) -> Vec<&'a Image> {
    let mut used: Vec<&Image> = Vec::new();
    let Ok(mut file) = File::open(log) else { return used };
    if file.seek(SeekFrom::Start(start)).is_err() {
        return used;
    }
    let mut log = BufReader::new(file);
    // The end of the line so far: a step may print one of any length.
    let mut line: Vec<u8> = Vec::new();
    while let Some(read) = log.fill_buf().ok().filter(|read| !read.is_empty()) {
        let (part, ended) = match read.iter().position(|byte| *byte == b'\n') {
            Some(at) => (read.get(..at).unwrap_or_default(), true),
            None => (read, false),
        };
        line.extend_from_slice(part.get(part.len().saturating_sub(LINE_END)..).unwrap_or_default());
        line.drain(..line.len().saturating_sub(LINE_END));
        if ended {
            let named =
                named(&line).and_then(|id| index.images.iter().find(|image| image.id.starts_with(id)));
            if let Some(image) = named.filter(|image| !used.iter().any(|one| one.id == image.id)) {
                used.push(image);
            }
            line.clear();
        }
        let taken = part.len() + usize::from(ended);
        log.consume(taken);
    }
    used
}

/// The image a line of buildah's names, by its id or the start of it, after whatever a step printed and did not end.
fn named(line: &[u8]) -> Option<&str> {
    let line = std::str::from_utf8(line.rsplit(|byte| *byte == b'>').next()?).ok()?;
    let id = line.trim();
    let id = id.strip_prefix("Using cache ").unwrap_or(id);
    (id.len() >= 12 && id.bytes().all(|byte| byte.is_ascii_hexdigit())).then_some(id)
}

#[cfg(test)]
#[path = "last_build_tests.rs"]
mod tests;
