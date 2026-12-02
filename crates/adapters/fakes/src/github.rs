//! GitHub's sign-in, in memory: a test says who will sign in and gets the code GitHub would send back.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};

use weft_domain::{GitHubLogin, GitHubUser, LoginError};
use weft_ports::{GitHubError, GitHubSignIn};

use crate::lock;

#[derive(Debug, Default)]
pub struct FakeGitHub {
    codes: Mutex<BTreeMap<String, GitHubUser>>,
    next: AtomicU64,
}

impl FakeGitHub {
    /// The code GitHub would send back once `login` signs in, as a member of `orgs` and `teams` (`org/team`).
    pub fn sign_in_as(
        &self,
        id: u64,
        login: &str,
        orgs: &[&str],
        teams: &[&str],
    ) -> Result<String, LoginError> {
        let lower = |names: &[&str]| names.iter().map(|n| n.to_ascii_lowercase()).collect::<BTreeSet<_>>();
        let login = GitHubLogin::parse(login)?;
        let user = GitHubUser { id, login, name: None, orgs: lower(orgs), teams: lower(teams) };
        let code = format!("code-{}", self.next.fetch_add(1, Ordering::Relaxed));
        lock(&self.codes).insert(code.clone(), user);
        Ok(code)
    }
}

/// Percent-encodes everything but unreserved characters.
fn encode(text: &str) -> String {
    text.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => (b as char).to_string(),
            _ => format!("%{b:02X}"),
        })
        .collect()
}

impl GitHubSignIn for FakeGitHub {
    fn authorize_url(&self, state: &str, redirect_uri: &str) -> String {
        format!(
            "https://github.test/login/oauth/authorize?client_id=fake&scope={}&state={}&redirect_uri={}",
            encode("read:org"),
            encode(state),
            encode(redirect_uri)
        )
    }

    async fn identify(&self, code: &str, _redirect_uri: &str) -> Result<GitHubUser, GitHubError> {
        lock(&self.codes).remove(code).ok_or_else(|| GitHubError::Refused("bad_verification_code".to_owned()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn make() -> ((FakeGitHub, String), ()) {
        let github = FakeGitHub::default();
        let code = github.sign_in_as(583_231, "Octocat", &["Acme"], &["Acme/design"]).unwrap();
        ((github, code), ())
    }

    fn run<F: std::future::Future>(future: F) -> F::Output {
        weft_testkit::block_on(future)
    }

    weft_testkit::github_sign_in_contract!(async make(), run);
}
