//! GitHub sign-in as the control plane holds it: whichever adapter it was given, behind one object-safe
//! trait, so `AppState` needs no type parameter for it.

use std::future::Future;
use std::pin::Pin;

use weft_domain::GitHubUser;
use weft_ports::{GitHubError, GitHubSignIn, SentFor};

pub trait SignInWithGitHub: Send + Sync {
    fn authorize_url(&self, state: &str, redirect_uri: &str, sent_for: SentFor<'_>) -> String;

    fn identify<'a>(
        &'a self,
        code: &'a str,
        redirect_uri: &'a str,
        verifier: Option<&'a str>,
    ) -> Pin<Box<dyn Future<Output = Result<GitHubUser, GitHubError>> + Send + 'a>>;
}

impl<T: GitHubSignIn> SignInWithGitHub for T {
    fn authorize_url(&self, state: &str, redirect_uri: &str, sent_for: SentFor<'_>) -> String {
        GitHubSignIn::authorize_url(self, state, redirect_uri, sent_for)
    }

    fn identify<'a>(
        &'a self,
        code: &'a str,
        redirect_uri: &'a str,
        verifier: Option<&'a str>,
    ) -> Pin<Box<dyn Future<Output = Result<GitHubUser, GitHubError>> + Send + 'a>> {
        Box::pin(GitHubSignIn::identify(self, code, redirect_uri, verifier))
    }
}
