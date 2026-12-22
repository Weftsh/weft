//! Brings the images a build starts from into the store every project's builds read (`bases`).
//!
//! One is pulled the first time a build names it, and then asked for again once a day: a tag moves (`node:22` is a newer
//! image every week or two), and a server that never looked again would have built every app on what the tag was the
//! first time, without the security fixes made since. A name with a digest means one image for good and is never asked
//! for again.
//!
//! What is there is good enough to build with, so asking may cost a build a few seconds and never more than that, or its
//! end: a registry that does not answer, refuses or limits how often it is asked leaves the kept image in use, and the
//! build's log says so. Only a newer image that is on its way is waited for, as the first one was.

use std::collections::BTreeSet;
use std::ffi::OsString;
use std::path::Path;
use std::time::Duration;

use weft_os::PrivateDir;
use weft_ports::ImageBuildError;

use super::Buildah;
use super::base_images::Mark;
use super::build::{Task, unavailable};
use super::index::Index;
use super::run::{Limit, Outcome, answered, say};
use super::store::Store;

/// How long after it was last asked for an image is asked for again.
const ASKED_AGAIN: Duration = Duration::from_secs(86_400);

/// How long a build waits for an image it has one of.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Patience {
    /// For the registry to say what the image is now.
    pub(crate) answer: Duration,
    /// For a newer one to be there, from the start.
    pub(crate) newer: Duration,
}

impl Default for Patience {
    fn default() -> Self {
        Self { answer: Duration::from_secs(5), newer: Duration::from_secs(300) }
    }
}

impl Buildah {
    /// Has `images` in the store every project's builds start from, each marked as started from now, in no more than
    /// `left` says there is. What goes wrong with one that was never there is in the log and otherwise left to the
    /// build, which asks for the image again and says what became of it. Whether every registry answered: a build waits
    /// for one that does not once.
    pub(crate) fn bring_in(
        &self,
        images: &BTreeSet<String>,
        left: &dyn Fn() -> Duration,
        log: &Path,
    ) -> Result<bool, ImageBuildError> {
        let base = self.stores.base().map_err(unavailable("base images"))?;
        let _building = base.building().map_err(unavailable("base images"))?;
        let mut answering = true;
        for image in images {
            let mark = Mark::of(&base, image);
            if mark.used() {
                answering = answering && self.ask_again(&base, image, left(), log);
            } else if self.pull_as(&base, image, &["--retry", "0"], Limit::all(left()), log)?.succeeded {
                mark.asked();
            }
        }
        Ok(answering)
    }

    /// Asks again for the images builds pulled into `store`, a project's own, themselves: what a `COPY --from=` names,
    /// and a `FROM` put together in ways `bases` does not read.
    pub(crate) fn ask_for_its_own(&self, store: &Store, left: &dyn Fn() -> Duration, log: &Path) {
        let index = Index::of(store).unwrap_or_default();
        let names: BTreeSet<&String> = index.images.iter().flat_map(|image| &image.names).collect();
        let mut pulled = names.into_iter().filter(|name| !name.starts_with("localhost/"));
        let _ = pulled.all(|name| self.ask_again(store, name, left(), log));
    }

    /// Asks the registry for `image` as it is now, which `store` has, where a build last did more than a day ago.
    /// Whether it answered.
    fn ask_again(&self, store: &Store, image: &str, left: Duration, log: &Path) -> bool {
        let mark = Mark::of(store, image);
        if image.contains('@') || mark.asked_ago().is_some_and(|ago| ago < ASKED_AGAIN) {
            return true;
        }
        // Said first: once a day is once, however it goes and whatever else is built meanwhile.
        mark.asked();
        let Patience { answer, newer } = self.patience;
        let limit = Limit { all: newer.min(left), answer: Some(answer) };
        // buildah tries four times, two seconds apart, unless told otherwise, and takes 0 for not being told.
        let how = ["--policy", "always", "--retry", "1", "--retry-delay", "1ms"];
        let (answered, why) = match self.pull_as(store, image, &how, limit, log) {
            Ok(outcome) if outcome.succeeded => return true,
            Ok(outcome) if !outcome.timed_out => {
                (true, outcome.tail.lines().last().unwrap_or("its registry refused").to_owned())
            }
            Ok(outcome) if answered(&outcome.tail) => {
                (true, format!("a newer one was not here within {} s", newer.as_secs()))
            }
            Ok(_) => (false, format!("its registry did not answer within {} s", answer.as_secs())),
            Err(error) => (true, error.to_string()),
        };
        say(log, &format!("building on the {image} pulled before, to be asked for again in a day: {why}"));
        answered
    }

    fn pull_as(
        &self,
        store: &Store,
        image: &str,
        how: &[&str],
        limit: Limit,
        log: &Path,
    ) -> Result<Outcome, ImageBuildError> {
        // An empty folder to run in: nothing `image` could name on a disk is there.
        let tmp =
            PrivateDir::in_folder(&store.tmp(), "pull").map_err(unavailable("a folder to pull into"))?;
        self.behind_the_wall(
            store,
            Task {
                label: format!("buildah pull {image}"),
                args: ["pull"].iter().chain(how).chain(&[image]).map(OsString::from).collect(),
                // The layers a project's store lacks are in the base images'.
                seen: vec![self.stores.base_images().dir().to_owned()],
                tmp: tmp.path().to_owned(),
                cwd: tmp.path(),
                limit,
                log,
            },
        )
    }
}

#[cfg(test)]
#[path = "pull_tests.rs"]
mod tests;
