//! Signing in with GitHub (decision 0013).

use std::future::Future;

use weft_domain::GitHubUser;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum GitHubError {
    /// The code is unknown, used already or expired, or the person said no: they sign in again.
    #[error("GitHub did not accept the sign-in: {0}")]
    Refused(String),
    #[error("GitHub could not be reached: {0}")]
    Unavailable(String),
}

/// GitHub's OAuth web flow for one OAuth app.
///
/// - `authorize_url` sends a person to GitHub, asking to read their organisations and teams, with `state` and
///   `redirect_uri` carried back unchanged.
/// - `identify` turns the code GitHub sent back into who signed in. A code works once: a second use, or a code
///   GitHub never issued, is `Refused`. Logins, organisations and teams come back lowercase.
pub trait GitHubSignIn: Send + Sync {
    fn authorize_url(&self, state: &str, redirect_uri: &str) -> String;

    fn identify(
        &self,
        code: &str,
        redirect_uri: &str,
    ) -> impl Future<Output = Result<GitHubUser, GitHubError>> + Send;
}

/// Shared GitHub sign-in: what the control plane and a test can both hold.
impl<T: GitHubSignIn + ?Sized> GitHubSignIn for std::sync::Arc<T> {
    fn authorize_url(&self, state: &str, redirect_uri: &str) -> String {
        (**self).authorize_url(state, redirect_uri)
    }

    fn identify(
        &self,
        code: &str,
        redirect_uri: &str,
    ) -> impl Future<Output = Result<GitHubUser, GitHubError>> + Send {
        (**self).identify(code, redirect_uri)
    }
}
