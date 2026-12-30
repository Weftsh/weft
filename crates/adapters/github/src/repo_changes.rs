//! `RepoChanges` over GitHub's comparison of two commits (`GET /repos/{owner}/{repo}/compare/{base}...{head}`). A token
//! that reads the repository's contents is all it takes (decision 0045), and a public one takes none. The answer
//! carries the changed lines themselves: they are passed over as it is read, and no error quotes any of it.

use serde::Deserialize;
use serde_json::error::Category;
use weft_domain::{RepoRef, RepoToken};
use weft_ports::{
    ChangedFiles, Changes, ChangesBase, MOST_ANSWER, RepoChanges, RepoChangesError, read_at_most,
};
use weft_reach::Trust;

/// The most files GitHub names in one comparison, whatever page is asked for. At this many there may be more.
const MOST_FILES: usize = 300;

#[derive(Clone)]
pub struct GitHubRepoChanges {
    /// None: calls go as anyone's would, and see public repositories alone.
    token: Option<String>,
    /// `https://api.github.com`
    api: String,
    http: ureq::Agent,
}

impl std::fmt::Debug for GitHubRepoChanges {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("GitHubRepoChanges").field("api", &self.api).finish_non_exhaustive()
    }
}

#[derive(Deserialize)]
struct Comparison {
    status: Option<String>,
    files: Option<Vec<File>>,
}

#[derive(Deserialize)]
struct File {
    filename: String,
    status: String,
    /// The name it had, for a file that moved. A copy has one too, of a file that is still there unchanged.
    previous_filename: Option<String>,
}

impl GitHubRepoChanges {
    /// On `api` with no token of its own: each repository's is handed to `holding`.
    pub fn without_token(api: &str, trust: &Trust) -> Self {
        Self { token: None, api: api.trim_end_matches('/').to_owned(), http: crate::calling(trust) }
    }

    fn between_blocking(
        &self,
        repo: &RepoRef,
        base: &ChangesBase,
        head: &str,
    ) -> Result<Changes, RepoChangesError> {
        base.check_with(head)?;
        let base = match base {
            ChangesBase::Commit(id) => id.clone(),
            // `heads/`: a branch named as a tag or a commit is would be asked for as that one.
            ChangesBase::Branch(name) => crate::encode(&format!("heads/{name}")),
        };
        // `per_page` counts commits, of which none is wanted: the files are all on the first page, or too many to say.
        // ast-grep-ignore: first-page-of-a-github-list -- a comparison is no list, and more pages name no more files.
        let path = format!("/repos/{repo}/compare/{base}...{head}?per_page=1");
        changes_in(self.compared(&path)?)
            .map_err(|why| RepoChangesError::Unavailable(format!("GitHub's answer to {path} {why}")))
    }

    fn compared(&self, path: &str) -> Result<Comparison, RepoChangesError> {
        let request = self
            .http
            .get(format!("{}{path}", self.api))
            .header("accept", "application/vnd.github+json")
            .header("x-github-api-version", "2022-11-28");
        let request = match &self.token {
            Some(token) => request.header("authorization", format!("Bearer {token}")),
            None => request,
        };
        let unread = |why: String| RepoChangesError::Unavailable(format!("{path}: {why}"));
        let mut response = request.call().map_err(|e| unread(e.to_string()))?;
        let status = response.status().as_u16();
        let said = format!("GitHub answered {status} to {path}");
        match status {
            200 => {}
            401 | 403 | 404 => return Err(RepoChangesError::Refused(said)),
            _ => return Err(RepoChangesError::Unavailable(said)),
        }
        let body =
            read_at_most(response.body_mut().as_reader(), MOST_ANSWER).map_err(|e| unread(e.to_string()))?;
        // serde's own words quote what it met, which may be a line of private code.
        serde_json::from_slice(&body).map_err(|e| {
            let is = if e.classify() == Category::Data { "not a comparison" } else { "not whole JSON" };
            unread(format!("the answer is {is}, at line {}, column {}", e.line(), e.column()))
        })
    }
}

/// What GitHub's comparison says, or what is wrong with it.
fn changes_in(comparison: Comparison) -> Result<Changes, &'static str> {
    let base_in_history = match comparison.status.as_deref() {
        Some("ahead" | "identical") => true,
        Some("behind" | "diverged") => false,
        Some(_) => return Err("has a status Weft does not know"),
        None => return Err("has no status"),
    };
    let named = comparison.files.ok_or("names no files, not even none")?;
    if named.len() >= MOST_FILES {
        return Ok(Changes { files: ChangedFiles::TooManyToSay, base_in_history });
    }
    let mut files = Vec::with_capacity(named.len());
    for file in named {
        if file.status == "renamed" {
            files.push(file.previous_filename.ok_or("has a file that moved from nowhere")?);
        }
        files.push(file.filename);
    }
    Ok(Changes { files: ChangedFiles::All(files), base_in_history })
}

impl RepoChanges for GitHubRepoChanges {
    async fn between(
        &self,
        repo: &RepoRef,
        base: &ChangesBase,
        head: &str,
    ) -> Result<Changes, RepoChangesError> {
        let (github, repo, base, head) = (self.clone(), repo.clone(), base.clone(), head.to_owned());
        tokio::task::spawn_blocking(move || github.between_blocking(&repo, &base, &head))
            .await
            .map_err(|e| RepoChangesError::Unavailable(e.to_string()))?
    }

    fn holding(&self, token: &RepoToken) -> Self {
        Self { token: Some(token.reveal().to_owned()), ..self.clone() }
    }
}

#[cfg(test)]
#[path = "repo_changes_tests.rs"]
mod tests;
