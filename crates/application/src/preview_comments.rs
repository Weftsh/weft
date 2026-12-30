//! The comment on each open pull request that says where its branch's preview is and how its build stands
//! (decision 0032). One comment per project and pull request, edited as builds start and finish; a
//! repository that builds several projects gets one comment for each. A private project's comment names the address its
//! networks reach in the link's place (decision 0167).

use weft_domain::network::INTERNAL_SUFFIX;
use weft_domain::{
    CommentMarker, KeptComment, Markdown, ProjectId, ProjectSlug, RepoRef, Revision, RevisionStatus,
    SmokeTest,
};
use weft_ports::{PullRequestError, PullRequests};

/// Where a branch's preview stands, for its comment.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PreviewNote<'a> {
    pub id: &'a ProjectId,
    pub project: &'a ProjectSlug,
    pub branch: &'a str,
    /// Where the branch's preview serves; `None` for a private project's, which has no public address (decision 0167).
    pub url: Option<&'a str>,
    /// The branch's newest deployment, if it has one.
    pub latest: Option<&'a Revision>,
    /// Where the newest was skipped: the one before it that answers for the branch still, if one does.
    pub before: Option<&'a Revision>,
}

/// The comment, in GitHub's Markdown: Weft's own words, with what the build's server or the repository said as code.
pub fn comment(note: &PreviewNote<'_>) -> KeptComment {
    let project = note.project;
    let words = Markdown::default()
        .says("**Weft preview** of ")
        .code(note.branch)
        .says(" for **")
        .project(project)
        .says("**\n\n");
    let words = match note.latest {
        Some(latest) if latest.removed.is_some() => removed(words, latest),
        Some(latest) if latest.status == RevisionStatus::Skipped && note.before.is_none() => {
            only_skipped(words, latest)
        }
        _ => standing(words, note),
    };
    let words = words.says(" Its logs: `weft logs ").project(project).says("`.");
    KeptComment::new(CommentMarker::of(project, note.id), Some(CommentMarker::by_name(project)), &words)
}

/// Where the preview is, how its build stands and who may open it.
fn standing(words: Markdown, note: &PreviewNote<'_>) -> Markdown {
    let words = words
        .table(&[
            ("Status", status(note.latest)),
            ("Preview", preview(note)),
            ("Deployment", note.latest.map(deployment).unwrap_or_default()),
        ])
        .says("\n");
    let words = match note.before {
        Some(before) => words
            .says("The newest push was skipped, so the preview is the one from before: ")
            .then(&deployment(before))
            .says(". "),
        None => words,
    };
    let words = match note.latest.and_then(|revision| revision.smoke.as_ref()) {
        Some(test) => words.then(&smoke_lines(note.url, test)),
        None => words,
    };
    words.then(&who_opens(note))
}

/// A removed preview (decision 0258) answers at no address, so none is said, its screenshot's neither.
fn removed(words: Markdown, latest: &Revision) -> Markdown {
    words
        .table(&[("Preview", Markdown::default().says("Removed")), ("Deployment", deployment(latest))])
        .says("\nDeploying the branch again brings it back.")
}

/// A branch whose newest push was skipped, with nothing before it that answers: no address is said, nor who may open it.
fn only_skipped(words: Markdown, latest: &Revision) -> Markdown {
    words
        .table(&[
            ("Status", status(Some(latest))),
            ("Preview", Markdown::default().says("None")),
            ("Deployment", deployment(latest)),
        ])
        .says("\nThere is no preview: the newest push was skipped, and nothing deployed before it answers.")
}

fn status(latest: Option<&Revision>) -> Markdown {
    let says = |words| Markdown::default().says(words);
    // The first line of why, as the server said it.
    let because =
        |why: &Option<String>, before, otherwise| match why.as_deref().and_then(|w| w.lines().next()) {
            Some(line) => says(before).code(line),
            None => says(before).says(otherwise),
        };
    let Some(revision) = latest else { return says("Waiting for its first build") };
    match revision.status {
        RevisionStatus::Building => says("Building"),
        RevisionStatus::Ready => says("Ready"),
        RevisionStatus::Failed => because(&revision.failure, "Failed: ", "the build failed"),
        RevisionStatus::Skipped => because(&revision.failure, "Skipped: ", "the project's rules skipped it"),
    }
}

fn deployment(revision: &Revision) -> Markdown {
    let id = Markdown::default().code(revision.id.as_str());
    match revision.commit.as_deref() {
        Some(commit) => id.says(" at ").code(commit.get(..7).unwrap_or(commit)),
        None => id,
    }
}

/// The address a private project's preview has for the same branch's previews in its networks, and for nobody else.
fn internal(note: &PreviewNote<'_>) -> Markdown {
    Markdown::default().code(&format!("http://{}{INTERNAL_SUFFIX}", note.project))
}

fn preview(note: &PreviewNote<'_>) -> Markdown {
    match note.url {
        Some(url) => Markdown::default().address(url),
        None => Markdown::default().says("Private: ").then(&internal(note)),
    }
}

fn who_opens(note: &PreviewNote<'_>) -> Markdown {
    let words = Markdown::default();
    match note.url {
        Some(_) => {
            words.says("It opens for people signed in with GitHub who may see ").project(note.project).says(".")
        }
        // Its preview names answer no visitor: only the same branch's previews in its networks reach it.
        None => words
            .project(note.project)
            .says(
                " is private: it has no public address, and only this branch's previews of the projects in its \
                 networks reach it, at ",
            )
            .then(&internal(note))
            .says("."),
    }
}

/// How the preview answered its smoke test, and its screenshot linked to the preview (decision 0084), as a paragraph.
/// A private preview's picture is not shown: nobody who reads the comment could open it.
fn smoke_lines(url: Option<&str>, test: &SmokeTest) -> Markdown {
    let says = Markdown::default().says("Smoke test: `GET /` ");
    let says = match test.status {
        Some(status) => says.says("answered ").figure(u64::from(status)).says(" in "),
        None => says.says("got no answer in "),
    };
    let says = took(says, test.millis);
    let says = match (test.status, test.note.as_deref()) {
        (_, None) => says,
        (Some(_), Some(note)) => says.says("; ").code(note),
        (None, Some(note)) => says.says(": ").code(note),
    };
    let says = match test.screenshot.as_ref().zip(url) {
        Some((token, url)) => {
            let picture = format!("{}{}", url.trim_end_matches('/'), token.path());
            says.says("\n\n[![The preview's front page](")
                .address(&picture)
                .says(")](")
                .address(url)
                .says(")")
        }
        None => says,
    };
    says.says("\n\n")
}

/// `312 ms`, `4.1 s`.
fn took(says: Markdown, millis: u64) -> Markdown {
    if millis < 1_000 {
        return says.figure(millis).says(" ms");
    }
    says.figure(millis / 1_000).says(".").figure(millis % 1_000 / 100).says(" s")
}

#[derive(Debug)]
pub struct PreviewComments<'a, P: ?Sized> {
    pub pull_requests: &'a P,
}

impl<P: PullRequests + ?Sized> PreviewComments<'_, P> {
    /// Puts the note on every open pull request of the branch; how many there were.
    pub async fn tell(&self, repo: &RepoRef, note: &PreviewNote<'_>) -> Result<usize, PullRequestError> {
        let pulls = self.pull_requests.open_for(repo, note.branch).await?;
        let comment = comment(note);
        for number in &pulls {
            self.pull_requests.upsert_comment(repo, *number, &comment).await?;
        }
        Ok(pulls.len())
    }
}

#[cfg(test)]
#[path = "preview_comments_tests.rs"]
mod tests;
