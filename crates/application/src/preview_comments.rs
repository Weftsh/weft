//! The comment on each open pull request that says where its branch's preview is and how its build stands
//! (decision 0032). One comment per project and pull request, edited as builds start and finish; a
//! repository that builds several projects gets one comment for each.

use weft_domain::{ProjectSlug, RepoRef, Revision, RevisionStatus};
use weft_ports::{PullRequestError, PullRequests};

/// Where a branch's preview stands, for its comment.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PreviewNote<'a> {
    pub project: &'a ProjectSlug,
    pub branch: &'a str,
    /// Where the branch's preview serves.
    pub url: &'a str,
    /// The branch's newest deployment, if it has one.
    pub latest: Option<&'a Revision>,
}

/// What marks a project's comment as this platform's, so the next update edits it rather than adding one.
pub fn marker(project: &ProjectSlug) -> String {
    format!("<!-- weft:preview {project} -->")
}

/// The comment, in GitHub's Markdown.
pub fn comment_body(note: &PreviewNote<'_>) -> String {
    let status = match note.latest.map(|r| (r.status, r.failure.as_deref())) {
        None => "Waiting for its first build".to_owned(),
        Some((RevisionStatus::Building, _)) => "Building".to_owned(),
        Some((RevisionStatus::Ready, _)) => "Ready".to_owned(),
        Some((RevisionStatus::Failed, why)) => {
            let first = why.and_then(|why| why.lines().next()).unwrap_or("the build failed");
            format!("Failed: {}", first.replace('|', "\\|"))
        }
        Some((RevisionStatus::Skipped, why)) => {
            let first = why.and_then(|why| why.lines().next()).unwrap_or("the project's rules skipped it");
            format!("Skipped: {}", first.replace('|', "\\|"))
        }
    };
    let deployment = note.latest.map_or_else(String::new, |r| match r.commit.as_deref() {
        Some(commit) => format!("`{}` at `{}`", r.id, commit.get(..7).unwrap_or(commit)),
        None => format!("`{}`", r.id),
    });
    format!(
        "{marker}\n**Weft preview** of `{branch}` for **{project}**\n\n| Status | Preview | Deployment |\n| --- | --- | \
         --- |\n| {status} | {url} | {deployment} |\n\nIt opens for people signed in with GitHub who may see \
         {project}. Its logs: `weft logs {project}`.",
        marker = marker(note.project),
        branch = note.branch,
        project = note.project,
        url = note.url,
    )
}

#[derive(Debug)]
pub struct PreviewComments<'a, P: ?Sized> {
    pub pull_requests: &'a P,
}

impl<P: PullRequests + ?Sized> PreviewComments<'_, P> {
    /// Puts the note on every open pull request of the branch; how many there were.
    pub async fn tell(&self, repo: &RepoRef, note: &PreviewNote<'_>) -> Result<usize, PullRequestError> {
        let pulls = self.pull_requests.open_for(repo, note.branch).await?;
        let body = comment_body(note);
        for number in &pulls {
            self.pull_requests.upsert_comment(repo, *number, &marker(note.project), &body).await?;
        }
        Ok(pulls.len())
    }
}

#[cfg(test)]
#[path = "preview_comments_tests.rs"]
mod tests;
