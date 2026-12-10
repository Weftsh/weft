//! The comment on each open pull request that says where its branch's preview is and how its build stands
//! (decision 0032). One comment per project and pull request, edited as builds start and finish; a
//! repository that builds several projects gets one comment for each. A private project's comment names the address its
//! networks reach in the link's place (decision 0167).

use weft_domain::network::INTERNAL_SUFFIX;
use weft_domain::{ProjectSlug, RepoRef, Revision, RevisionStatus, SmokeTest};
use weft_ports::{PullRequestError, PullRequests};

/// Where a branch's preview stands, for its comment.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PreviewNote<'a> {
    pub project: &'a ProjectSlug,
    pub branch: &'a str,
    /// Where the branch's preview serves; `None` for a private project's, which has no public address (decision 0167).
    pub url: Option<&'a str>,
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
    let smoke = note
        .latest
        .and_then(|r| r.smoke.as_ref())
        .map_or_else(String::new, |test| smoke_lines(note.url, test));
    let project = note.project;
    let (preview, who) = match note.url {
        Some(url) => {
            (url.to_owned(), format!("It opens for people signed in with GitHub who may see {project}."))
        }
        // Its preview names answer no visitor: only the same branch's previews in its networks reach it.
        None => {
            let internal = format!("`http://{project}{INTERNAL_SUFFIX}`");
            let who = format!(
                "{project} is private: it has no public address, and only this branch's previews of the projects in \
                 its networks reach it, at {internal}."
            );
            (format!("Private: {internal}"), who)
        }
    };
    format!(
        "{marker}\n**Weft preview** of `{branch}` for **{project}**\n\n| Status | Preview | Deployment |\n| --- | --- | \
         --- |\n| {status} | {preview} | {deployment} |\n\n{smoke}{who} Its logs: `weft logs {project}`.",
        marker = marker(project),
        branch = note.branch,
    )
}

/// How the preview answered its smoke test, and its screenshot linked to the preview (decision 0084), as a paragraph.
/// A private preview's picture is not shown: nobody who reads the comment could open it.
fn smoke_lines(url: Option<&str>, test: &SmokeTest) -> String {
    // A note is the server's words about the app's answer: nothing in it is read as markup.
    let said = test.said().replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
    let said = said.strip_prefix("GET / ").map_or_else(|| said.clone(), |rest| format!("`GET /` {rest}"));
    let picture = test.screenshot.as_ref().zip(url).map_or_else(String::new, |(token, url)| {
        let base = url.trim_end_matches('/');
        format!("\n\n[![The preview's front page]({base}{})]({url})", token.path())
    });
    format!("Smoke test: {said}{picture}\n\n")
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
