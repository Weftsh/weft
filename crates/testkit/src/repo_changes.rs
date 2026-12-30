//! The `RepoChanges` contract: `weft_testkit::repo_changes_contract!((host, guard))`, where `host` is the adapter,
//! holding no token, with a way to say what a comparison comes to (`ChangesHost`), as a test sets up a code host.

use weft_domain::{RepoRef, RepoToken, Timestamp};
use weft_ports::{ChangedFiles, Changes, ChangesBase, RepoChanges, RepoChangesError};

/// What happened to a file between two commits.
#[derive(Debug, Clone, Copy)]
pub enum Touched {
    Added(&'static str),
    Changed(&'static str),
    Removed(&'static str),
    Moved { from: &'static str, to: &'static str },
}

/// A code host a test can set up. It answers whoever asks, and knows no comparison but those it was given.
pub trait ChangesHost: RepoChanges + Sized {
    fn compared(
        &self,
        repo: &RepoRef,
        base: &ChangesBase,
        head: &str,
        base_in_history: bool,
        files: &[Touched],
    );
    /// The same, with more files than the code host lists.
    fn compared_past_the_most(&self, repo: &RepoRef, base: &ChangesBase, head: &str);
    /// The token each question came with, in order.
    fn askers(&self) -> Vec<Option<String>>;
}

fn shop() -> RepoRef {
    RepoRef::parse("acme/shop").unwrap()
}

fn commit(digit: &str) -> ChangesBase {
    ChangesBase::Commit(digit.repeat(40))
}

fn branch(name: &str) -> ChangesBase {
    ChangesBase::Branch(name.to_owned())
}

fn head() -> String {
    "f".repeat(40)
}

fn all(files: &[&str], base_in_history: bool) -> Result<Changes, RepoChangesError> {
    let files = ChangedFiles::All(files.iter().map(|&file| file.to_owned()).collect());
    Ok(Changes { files, base_in_history })
}

pub async fn names_each_changed_file_once_and_a_moved_one_under_both_its_names(host: &impl ChangesHost) {
    let files = [
        Touched::Added("web/new.ts"),
        Touched::Changed("web/app.ts"),
        Touched::Removed("web/old.ts"),
        Touched::Moved { from: "web/hook.ts", to: "services/hook.ts" },
    ];
    host.compared(&shop(), &commit("a"), &head(), true, &files);
    host.compared(&shop(), &commit("b"), &head(), true, &[]);
    let names = ["web/new.ts", "web/app.ts", "web/old.ts", "web/hook.ts", "services/hook.ts"];
    assert_eq!(host.between(&shop(), &commit("a"), &head()).await, all(&names, true));
    assert_eq!(host.between(&shop(), &commit("b"), &head()).await, all(&[], true));
}

pub async fn names_the_files_too_when_the_base_is_not_in_the_heads_history(host: &impl ChangesHost) {
    host.compared(&shop(), &commit("a"), &head(), false, &[Touched::Changed("web/app.ts")]);
    assert_eq!(host.between(&shop(), &commit("a"), &head()).await, all(&["web/app.ts"], false));
}

pub async fn names_no_file_when_there_are_too_many_to_say(host: &impl ChangesHost) {
    host.compared_past_the_most(&shop(), &commit("a"), &head());
    let changes = host.between(&shop(), &commit("a"), &head()).await.unwrap();
    assert_eq!(changes, Changes { files: ChangedFiles::TooManyToSay, base_in_history: true });
}

pub async fn asks_for_a_branch_by_its_whole_name(host: &impl ChangesHost) {
    let like_a_commit = "a".repeat(40);
    let names = ["a", "a/b", "a#b", "a?b", "a%2Fb", "a%b", "heads/a", "añb", &like_a_commit];
    let files = ["0", "1", "2", "3", "4", "5", "6", "7", "8"];
    for (name, file) in names.iter().zip(files) {
        host.compared(&shop(), &branch(name), &head(), true, &[Touched::Changed(file)]);
    }
    host.compared(&shop(), &commit("a"), &head(), true, &[Touched::Changed("the commit's")]);
    for (name, file) in names.iter().zip(files) {
        assert_eq!(host.between(&shop(), &branch(name), &head()).await, all(&[file], true), "{name}");
    }
    assert_eq!(host.between(&shop(), &commit("a"), &head()).await, all(&["the commit's"], true));
}

pub async fn refuses_what_the_code_host_does_not_have(host: &impl ChangesHost) {
    host.compared(&shop(), &commit("a"), &head(), true, &[]);
    let blog = RepoRef::parse("acme/blog").unwrap();
    for (repo, base) in [(&blog, commit("a")), (&shop(), commit("b")), (&shop(), branch("gone"))] {
        let answer = host.between(repo, &base, &head()).await;
        assert!(matches!(answer, Err(RepoChangesError::Refused(_))), "{repo} {base:?}: {answer:?}");
    }
}

pub async fn asks_nothing_that_could_be_taken_for_another_question(host: &impl ChangesHost) {
    let short = ChangesBase::Commit("abc1234".to_owned());
    let cases = [
        (short, head()),
        (branch("main...other"), head()),
        (branch(""), head()),
        (commit("a"), "main".to_owned()),
    ];
    for (base, head) in cases {
        let answer = host.between(&shop(), &base, &head).await;
        assert!(matches!(answer, Err(RepoChangesError::Refused(_))), "{base:?} {head}: {answer:?}");
    }
    assert_eq!(host.askers(), []);
}

pub async fn asks_with_the_token_it_is_given_and_with_none_otherwise(host: &impl ChangesHost) {
    host.compared(&shop(), &commit("a"), &head(), true, &[]);
    let held = host.holding(&RepoToken::new("ghs_the-teams", Timestamp::from_millis(1)));
    held.between(&shop(), &commit("a"), &head()).await.unwrap();
    host.between(&shop(), &commit("a"), &head()).await.unwrap();
    assert_eq!(host.askers(), [Some("ghs_the-teams".to_owned()), None]);
}

#[macro_export]
macro_rules! repo_changes_contract {
    (@cases $($how:tt)*) => {
        mod repo_changes_contract {
            #[allow(unused_imports)]
            use super::*;
            $crate::__contract_cases!(repo_changes; $($how)*;
                names_each_changed_file_once_and_a_moved_one_under_both_its_names,
                names_the_files_too_when_the_base_is_not_in_the_heads_history,
                names_no_file_when_there_are_too_many_to_say,
                asks_for_a_branch_by_its_whole_name,
                refuses_what_the_code_host_does_not_have,
                asks_nothing_that_could_be_taken_for_another_question,
                asks_with_the_token_it_is_given_and_with_none_otherwise);
        }
    };
    (async $make:expr, $run:path) => { $crate::repo_changes_contract!(@cases async $make, $run); };
    ($make:expr) => { $crate::repo_changes_contract!(@cases sync $make); };
}
