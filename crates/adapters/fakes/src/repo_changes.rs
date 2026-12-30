//! A code host's comparisons in memory: a test tells what changed between two commits, or that asking fails, and reads
//! back what was asked and with which token.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use weft_domain::{RepoRef, RepoToken};
use weft_ports::{Changes, ChangesBase, RepoChanges, RepoChangesError};

use crate::lock;

/// One question, as it was asked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AskedChanges {
    /// The token that asked; none when it was asked as anyone may.
    pub token: Option<String>,
    pub repo: RepoRef,
    pub base: ChangesBase,
    pub head: String,
}

type Told = BTreeMap<(RepoRef, ChangesBase, String), Result<Changes, RepoChangesError>>;

/// Clones, and what `holding` gives, share what was told and what was asked.
#[derive(Debug, Clone, Default)]
pub struct FakeRepoChanges {
    told: Arc<Mutex<Told>>,
    asked: Arc<Mutex<Vec<AskedChanges>>>,
    token: Option<String>,
}

impl FakeRepoChanges {
    /// What is answered from now on when `repo` is asked what changed from `base` to `head`.
    pub fn tell(
        &self,
        repo: &RepoRef,
        base: ChangesBase,
        head: &str,
        answer: Result<Changes, RepoChangesError>,
    ) {
        lock(&self.told).insert((repo.clone(), base, head.to_owned()), answer);
    }

    /// Every question so far, in order.
    pub fn asked(&self) -> Vec<AskedChanges> {
        lock(&self.asked).clone()
    }
}

impl RepoChanges for FakeRepoChanges {
    async fn between(
        &self,
        repo: &RepoRef,
        base: &ChangesBase,
        head: &str,
    ) -> Result<Changes, RepoChangesError> {
        base.check_with(head)?;
        let asked = AskedChanges {
            token: self.token.clone(),
            repo: repo.clone(),
            base: base.clone(),
            head: head.to_owned(),
        };
        lock(&self.asked).push(asked);
        let told = lock(&self.told).get(&(repo.clone(), base.clone(), head.to_owned())).cloned();
        told.unwrap_or_else(|| Err(RepoChangesError::Refused(format!("{repo} has no such two commits"))))
    }

    fn holding(&self, token: &RepoToken) -> Self {
        Self { token: Some(token.reveal().to_owned()), ..self.clone() }
    }
}

#[cfg(test)]
mod tests {
    use weft_ports::ChangedFiles;
    use weft_testkit::repo_changes::{ChangesHost, Touched};

    use super::*;

    impl ChangesHost for FakeRepoChanges {
        fn compared(
            &self,
            repo: &RepoRef,
            base: &ChangesBase,
            head: &str,
            base_in_history: bool,
            files: &[Touched],
        ) {
            let names = files.iter().flat_map(|file| match *file {
                Touched::Added(name) | Touched::Changed(name) | Touched::Removed(name) => vec![name],
                Touched::Moved { from, to } => vec![from, to],
            });
            let files = ChangedFiles::All(names.map(str::to_owned).collect());
            self.tell(repo, base.clone(), head, Ok(Changes { files, base_in_history }));
        }

        fn compared_past_the_most(&self, repo: &RepoRef, base: &ChangesBase, head: &str) {
            let changes = Changes { files: ChangedFiles::TooManyToSay, base_in_history: true };
            self.tell(repo, base.clone(), head, Ok(changes));
        }

        fn askers(&self) -> Vec<Option<String>> {
            self.asked().into_iter().map(|asked| asked.token).collect()
        }
    }

    weft_testkit::repo_changes_contract!((FakeRepoChanges::default(), ()));

    #[test]
    fn fails_as_it_is_told_and_says_what_it_was_asked() {
        let (fake, repo) = (FakeRepoChanges::default(), RepoRef::parse("acme/shop").unwrap());
        let (base, head) = (ChangesBase::Branch("main".to_owned()), "b".repeat(40));
        let down = Err(RepoChangesError::Unavailable("it is down".to_owned()));
        fake.tell(&repo, base.clone(), &head, down.clone());
        assert_eq!(weft_testkit::block_on(fake.between(&repo, &base, &head)), down);
        assert_eq!(fake.asked(), [AskedChanges { token: None, repo, base, head }]);
    }
}
