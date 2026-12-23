//! GitHub's sign-in, in memory: a test says who will sign in and gets the code GitHub would send back.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};

use weft_domain::{GitHubLogin, GitHubUser, LoginError, Timestamp};
use weft_ports::{GitHubError, GitHubSignIn, SentFor};

use crate::lock;

/// PKCE's S256, which a fake has no crate for.
type ChallengeOf = fn(&str) -> String;

#[derive(Debug, Default)]
pub struct FakeGitHub {
    codes: Mutex<BTreeMap<String, GitHubUser>>,
    /// The challenge each code was asked for with, for those that were, and what makes one of a verifier.
    challenges: Mutex<BTreeMap<String, (String, ChallengeOf)>>,
    /// The organisations each login is an admin of, by lowercased login.
    admins: Mutex<BTreeMap<String, BTreeSet<String>>>,
    /// When each login's account was made, by lowercased login: unknown for any not set, as GitHub never leaves it.
    made: Mutex<BTreeMap<String, Timestamp>>,
    next: AtomicU64,
}

impl FakeGitHub {
    /// `login` is an admin of `org` from their next sign-in on, and so a member of it.
    pub fn make_admin(&self, login: &str, org: &str) {
        lock(&self.admins).entry(login.to_ascii_lowercase()).or_default().insert(org.to_ascii_lowercase());
    }

    /// GitHub says `login`'s account was made at `at`, from their next sign-in on.
    pub fn made_at(&self, login: &str, at: Timestamp) {
        lock(&self.made).insert(login.to_ascii_lowercase(), at);
    }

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
        let admin_of = lock(&self.admins).get(login.as_str()).cloned().unwrap_or_default();
        let orgs = lower(orgs).into_iter().chain(admin_of.iter().cloned()).collect();
        let created_at = lock(&self.made).get(login.as_str()).copied();
        let user = GitHubUser { id, login, name: None, orgs, teams: lower(teams), admin_of, created_at };
        let code = format!("code-{}", self.next.fetch_add(1, Ordering::Relaxed));
        lock(&self.codes).insert(code.clone(), user);
        Ok(code)
    }

    /// `code` was asked for with `challenge`, so it works only with the verifier `challenge_of` makes it of.
    pub fn asked_with(&self, code: &str, challenge: &str, challenge_of: fn(&str) -> String) {
        lock(&self.challenges).insert(code.to_owned(), (challenge.to_owned(), challenge_of));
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
    fn authorize_url(&self, state: &str, redirect_uri: &str, sent_for: SentFor<'_>) -> String {
        let confirming = match sent_for {
            SentFor::SigningIn => String::new(),
            SentFor::Confirming { challenge } => format!(
                "&prompt=select_account&code_challenge={}&code_challenge_method=S256",
                encode(challenge)
            ),
        };
        format!(
            "https://github.test/login/oauth/authorize?client_id=fake&scope={}&state={}&redirect_uri={}{confirming}",
            encode("read:org"),
            encode(state),
            encode(redirect_uri)
        )
    }

    async fn identify(
        &self,
        code: &str,
        _redirect_uri: &str,
        verifier: Option<&str>,
    ) -> Result<GitHubUser, GitHubError> {
        let refused = || GitHubError::Refused("bad_verification_code".to_owned());
        let user = lock(&self.codes).remove(code).ok_or_else(refused)?;
        match lock(&self.challenges).remove(code) {
            Some((challenge, of)) if verifier.map(of).as_ref() != Some(&challenge) => Err(refused()),
            _ => Ok(user),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn make() -> ((FakeGitHub, String, String), ()) {
        let github = FakeGitHub::default();
        github.make_admin("octocat", "Acme");
        github.made_at("Octocat", Timestamp::from_millis(weft_testkit::github_sign_in::OCTOCAT_MADE));
        let code = || github.sign_in_as(583_231, "Octocat", &["Acme"], &["Acme/design"]).unwrap();
        let (code, confirming) = (code(), code());
        github.asked_with(&confirming, weft_testkit::github_sign_in::CHALLENGE, |verifier| {
            let theirs = verifier == weft_testkit::github_sign_in::VERIFIER;
            if theirs { weft_testkit::github_sign_in::CHALLENGE } else { "another" }.to_owned()
        });
        ((github, code, confirming), ())
    }

    fn run<F: std::future::Future>(future: F) -> F::Output {
        weft_testkit::block_on(future)
    }

    weft_testkit::github_sign_in_contract!(async make(), run);
}
