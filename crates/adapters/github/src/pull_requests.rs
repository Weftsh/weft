//! `PullRequests` over GitHub's REST API (decision 0032): the open pull requests of a branch, and one comment
//! on each that says where the branch's preview is. A token that may write pull requests' comments (a
//! fine-grained token with "Pull requests: write", or a classic one with `repo`) is all it takes. Through
//! `holding`, the same comments are made with a token Weft's GitHub App gave for one repository (decision 0092).
//! Every page of a list is read (`pages.rs`), so Weft finds its own comment however many came before it.

use std::time::Duration;

use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::json;
use weft_domain::{KeptComment, RepoRef, RepoToken};
use weft_ports::{PullRequestError, PullRequests};

/// What one call to GitHub may take.
const CALL_LIMIT: Duration = Duration::from_secs(15);

#[derive(Clone)]
pub struct GitHubPullRequests {
    /// None: calls go as anyone's would, and only a token given through `holding` writes.
    token: Option<String>,
    /// `https://api.github.com`
    api: String,
    http: ureq::Agent,
}

impl std::fmt::Debug for GitHubPullRequests {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("GitHubPullRequests").field("api", &self.api).finish_non_exhaustive()
    }
}

#[derive(Deserialize)]
struct Pull {
    number: u64,
}

#[derive(Deserialize)]
struct Comment {
    id: u64,
    #[serde(default)]
    body: String,
}

impl GitHubPullRequests {
    /// Pull requests on github.com, with `token`.
    pub fn new(token: &str) -> Self {
        Self::at(token, "https://api.github.com")
    }

    /// On another GitHub: Enterprise, or a stand-in in tests.
    pub fn at(token: &str, api: &str) -> Self {
        Self { token: Some(token.to_owned()), ..Self::without_token(api) }
    }

    /// On `api` with no token of its own: what Weft's GitHub App comments through, handing each installation's
    /// token to `holding`. Its own calls go as anyone's would, so GitHub lets them write nothing.
    pub fn without_token(api: &str) -> Self {
        let http = ureq::Agent::config_builder()
            .http_status_as_error(false)
            .timeout_global(Some(CALL_LIMIT))
            // Its own host alone: a redirect is never followed (decision 0111).
            .max_redirects(0)
            // Each call on a connection of its own: GitHub may close one kept for the next just as that call is
            // written on it (#2234).
            .max_idle_connections(0)
            .user_agent("weft-control-plane")
            .build()
            .into();
        Self { token: None, api: api.trim_end_matches('/').to_owned(), http }
    }

    /// `request` with GitHub's headers, and the token when there is one.
    fn headed<B>(&self, request: ureq::RequestBuilder<B>) -> ureq::RequestBuilder<B> {
        let request = request
            .header("accept", "application/vnd.github+json")
            .header("x-github-api-version", "2022-11-28");
        match &self.token {
            Some(token) => request.header("authorization", format!("Bearer {token}")),
            None => request,
        }
    }

    fn open_for_blocking(&self, repo: &RepoRef, branch: &str) -> Result<Vec<u64>, PullRequestError> {
        let head = crate::encode(&format!("{}:{branch}", repo.owner()));
        let pulls: Vec<Pull> = self.list(&format!("/repos/{repo}/pulls?state=open&head={head}"))?;
        Ok(pulls.into_iter().map(|pull| pull.number).collect())
    }

    fn upsert_blocking(
        &self,
        repo: &RepoRef,
        number: u64,
        kept: &KeptComment,
    ) -> Result<(), PullRequestError> {
        let comments: Vec<Comment> = self.list(&format!("/repos/{repo}/issues/{number}/comments"))?;
        // Another's comment may quote the marker: GitHub will not let this token edit it, so the next is tried.
        for comment in comments.iter().filter(|c| kept.is_in(&c.body)) {
            let path = format!("/repos/{repo}/issues/comments/{}", comment.id);
            match self.send("PATCH", &path, kept.body())? {
                200 => return Ok(()),
                403 | 404 => {}
                status => return Err(unavailable(status, &path)),
            }
        }
        let path = format!("/repos/{repo}/issues/{number}/comments");
        match self.send("POST", &path, kept.body())? {
            201 => Ok(()),
            401 | 403 | 404 => {
                Err(PullRequestError::Refused(format!("GitHub would not take a comment on {repo}#{number}")))
            }
            status => Err(unavailable(status, &path)),
        }
    }

    fn list<T: DeserializeOwned>(&self, path: &str) -> Result<Vec<T>, PullRequestError> {
        crate::pages::every_page(path, |page| self.get(page), PullRequestError::Unavailable)
    }

    fn get<T: DeserializeOwned>(&self, path: &str) -> Result<T, PullRequestError> {
        let mut response = self
            .headed(self.http.get(format!("{}{path}", self.api)))
            .call()
            .map_err(|e| PullRequestError::Unavailable(format!("{path}: {e}")))?;
        match response.status().as_u16() {
            200 => crate::json(response.body_mut()).map_err(PullRequestError::Unavailable),
            401 | 403 | 404 => {
                Err(PullRequestError::Refused(format!("GitHub answered {} to {path}", response.status())))
            }
            status => Err(unavailable(status, path)),
        }
    }

    /// A `PATCH` or `POST` of a comment's body; GitHub's status.
    fn send(&self, method: &str, path: &str, body: &str) -> Result<u16, PullRequestError> {
        let url = format!("{}{path}", self.api);
        let request = if method == "PATCH" { self.http.patch(url) } else { self.http.post(url) };
        let response = self
            .headed(request)
            .send_json(json!({ "body": body }))
            .map_err(|e| PullRequestError::Unavailable(format!("{path}: {e}")))?;
        Ok(response.status().as_u16())
    }
}

fn unavailable(status: u16, path: &str) -> PullRequestError {
    PullRequestError::Unavailable(format!("GitHub answered {status} to {path}"))
}

impl PullRequests for GitHubPullRequests {
    async fn open_for(&self, repo: &RepoRef, branch: &str) -> Result<Vec<u64>, PullRequestError> {
        let (github, repo, branch) = (self.clone(), repo.clone(), branch.to_owned());
        tokio::task::spawn_blocking(move || github.open_for_blocking(&repo, &branch))
            .await
            .map_err(|e| PullRequestError::Unavailable(e.to_string()))?
    }

    async fn upsert_comment(
        &self,
        repo: &RepoRef,
        number: u64,
        comment: &KeptComment,
    ) -> Result<(), PullRequestError> {
        let (github, repo, comment) = (self.clone(), repo.clone(), comment.clone());
        tokio::task::spawn_blocking(move || github.upsert_blocking(&repo, number, &comment))
            .await
            .map_err(|e| PullRequestError::Unavailable(e.to_string()))?
    }

    fn holding(&self, token: &RepoToken) -> Self {
        Self { token: Some(token.reveal().to_owned()), ..self.clone() }
    }
}

#[cfg(test)]
#[path = "pull_requests_tests.rs"]
mod tests;
