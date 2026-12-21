//! The commit message an earlier revision already kept (decision 0199).

use weft_domain::Revision;

/// The commit message an earlier revision of `commit` on `branch` already kept, newest first.
pub(crate) fn kept_message(revisions: &[Revision], branch: &str, commit: Option<&str>) -> Option<String> {
    let commit = commit?;
    revisions
        .iter()
        .find(|r| r.branch == branch && r.commit.as_deref() == Some(commit) && r.commit_message.is_some())
        .and_then(|r| r.commit_message.clone())
}
