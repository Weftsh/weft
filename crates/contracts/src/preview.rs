//! Preview sign-in on the wire (decision 0014): the grant the control plane signs, how a router reaches
//! sign-in, and the cookies and path both sides use.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use weft_domain::{AccessPolicy, GitHubIdentity};

/// The router's session cookie on a preview host: `<grant>~<verifier>`.
pub const PREVIEW_COOKIE: &str = "weft_preview";
/// The verifier a router keeps on a preview host while the browser signs in.
pub const PENDING_COOKIE: &str = "weft_pending";
/// Where a preview host takes a grant back from the control plane.
pub const PREVIEW_AUTH_PATH: &str = "/.weft/auth";
/// Where a router sends a browser to sign in, on the control plane.
pub const SIGN_IN_PATH: &str = "/v1/auth/preview";

/// Who may open one preview host, until when, signed by the control plane. It counts only for the browser
/// whose verifier digests to `challenge`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PreviewGrant {
    pub host: String,
    pub project: String,
    /// The GitHub login, lowercase.
    pub login: String,
    /// GitHub's number for the account, which stays its own when the login does not (decision
    /// 0219); none in a grant an older control plane signed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub github_id: Option<u64>,
    #[serde(flatten)]
    pub groups: NamedGroups,
    /// Milliseconds since the Unix epoch.
    pub issued_at: u64,
    pub expires_at: u64,
    pub challenge: String,
}

/// The organisations and teams GitHub listed for someone as they signed in, those a project's policy names alone. A
/// grant is read by whoever runs the server it is taken to, another customer's as often as not, and which others
/// someone belongs to is none of their business: so nothing makes one but [`NamedGroups::by`].
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct NamedGroups {
    orgs: Vec<String>,
    teams: Vec<String>,
}

impl NamedGroups {
    /// Of the organisations and teams `person` is in, those `policy` lets in, lowercase as it names them.
    pub fn by(policy: &AccessPolicy, person: &GitHubIdentity) -> Self {
        let named = |theirs: &BTreeSet<String>, names: &BTreeSet<String>| {
            theirs
                .iter()
                .map(|group| group.to_ascii_lowercase())
                .filter(|group| names.contains(group))
                .collect()
        };
        Self {
            orgs: named(&person.orgs, &policy.github_orgs),
            teams: named(&person.teams, &policy.github_teams),
        }
    }

    pub fn orgs(&self) -> BTreeSet<String> {
        self.orgs.iter().cloned().collect()
    }

    pub fn teams(&self) -> BTreeSet<String> {
        self.teams.iter().cloned().collect()
    }
}

pub(crate) fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

pub(crate) fn unhex(text: &str) -> Option<Vec<u8>> {
    if !text.len().is_multiple_of(2) {
        return None;
    }
    (0..text.len()).step_by(2).map(|i| u8::from_str_radix(text.get(i..i + 2)?, 16).ok()).collect()
}

impl PreviewGrant {
    /// `<hex JSON>.<hex signature>`, signed over the JSON's bytes.
    pub fn encode(&self, sign: impl FnOnce(&[u8]) -> Vec<u8>) -> String {
        let json = serde_json::to_vec(self).unwrap_or_default();
        let signature = sign(&json);
        format!("{}.{}", hex(&json), hex(&signature))
    }

    /// The grant, if `verify` accepts its signature over its bytes and they read back as a grant.
    pub fn decode(text: &str, verify: impl FnOnce(&[u8], &[u8]) -> bool) -> Option<Self> {
        let (json, signature) = text.split_once('.')?;
        let (json, signature) = (unhex(json)?, unhex(signature)?);
        if !verify(&json, &signature) {
            return None;
        }
        serde_json::from_slice(&json).ok()
    }
}

/// What a router needs to send people to sign in and to check what comes back.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PreviewSignIn {
    /// The control plane's address for browsers: sign-in is `<url>/v1/auth/preview`.
    pub url: String,
    /// The public key grants are signed with (`ed25519:<hex>`).
    pub key: String,
    /// The team's members, by GitHub login: who a project's default policy lets in.
    pub members: Vec<String>,
    /// GitHub's number for each of `members` who has signed in, by login: another account that takes one of their
    /// logins is not that member. An older control plane sends none, and an older router reads `members` alone.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub member_ids: BTreeMap<String, u64>,
}

impl PreviewSignIn {
    /// Whether the person `grant` names is one of the team's members: by their account's number where the grant and
    /// the list both have it, by login only where one of them does not.
    pub fn has_member(&self, grant: &PreviewGrant) -> bool {
        let Some(id) = grant.github_id else {
            return self.members.iter().any(|m| m.eq_ignore_ascii_case(&grant.login));
        };
        self.member_ids.values().any(|member| *member == id)
            || self
                .members
                .iter()
                .any(|m| m.eq_ignore_ascii_case(&grant.login) && !self.member_ids.contains_key(m))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn grant() -> PreviewGrant {
        PreviewGrant {
            host: "main--shop.preview.test".to_owned(),
            project: "prj_1".to_owned(),
            login: "octocat".to_owned(),
            github_id: Some(7),
            groups: NamedGroups { orgs: vec!["acme".to_owned()], teams: Vec::new() },
            issued_at: 1,
            expires_at: 2,
            challenge: "sha256:00".to_owned(),
        }
    }

    fn sign_in(member_ids: &[(&str, u64)]) -> PreviewSignIn {
        PreviewSignIn {
            url: "https://cp.test".to_owned(),
            key: "ed25519:00".to_owned(),
            members: vec!["hubot".to_owned(), "octocat".to_owned()],
            member_ids: member_ids.iter().map(|(login, id)| ((*login).to_owned(), *id)).collect(),
        }
    }

    #[test]
    fn a_member_is_the_account_that_signed_in_and_not_whoever_has_its_login() {
        let known = sign_in(&[("octocat", 7)]);
        assert!(known.has_member(&grant()));
        assert!(!known.has_member(&PreviewGrant { github_id: Some(9), ..grant() }), "it took the login");
        let renamed = PreviewGrant { login: "octocat-dev".to_owned(), ..grant() };
        assert!(known.has_member(&renamed), "the member, under the login they have now");
        let hubot = PreviewGrant { login: "hubot".to_owned(), github_id: Some(8), ..grant() };
        assert!(known.has_member(&hubot), "added by login, and not known yet");
        assert!(!known.has_member(&PreviewGrant {
            login: "monalisa".to_owned(),
            github_id: Some(1),
            ..grant()
        }));
    }

    /// Whoever runs the server a grant is taken to reads it, and may write any login into their own project's policy.
    #[test]
    fn a_grant_says_no_organisation_or_team_the_projects_policy_does_not_name() {
        let set = |names: &[&str]| names.iter().map(|n| (*n).to_owned()).collect::<BTreeSet<_>>();
        let person = GitHubIdentity {
            login: "octocat".to_owned(),
            orgs: set(&["Acme", "secret-co"]),
            teams: set(&["Acme/Design", "acme/layoffs"]),
            team_member: false,
        };
        let mut policy = AccessPolicy::default();
        assert_eq!(NamedGroups::by(&policy, &person), NamedGroups::default());
        policy.github_orgs = set(&["acme", "globex"]);
        policy.github_teams = set(&["acme/design"]);
        let named = NamedGroups::by(&policy, &person);
        assert_eq!((named.orgs(), named.teams()), (set(&["acme"]), set(&["acme/design"])));
        let signed = serde_json::to_value(PreviewGrant { groups: named, ..grant() }).unwrap();
        assert_eq!(
            (&signed["orgs"], &signed["teams"]),
            (&serde_json::json!(["acme"]), &serde_json::json!(["acme/design"])),
            "where the router of a release before reads them"
        );
    }

    #[test]
    fn a_grant_or_a_table_from_the_release_before_is_read_by_login() {
        assert!(sign_in(&[]).has_member(&grant()), "the control plane sent no numbers");
        let before = r#"{"host":"h","project":"prj_1","login":"octocat","orgs":[],"teams":[],"issued_at":1,"expires_at":2,"challenge":"c"}"#;
        let before: PreviewGrant = serde_json::from_str(before).unwrap();
        assert_eq!(before.github_id, None);
        assert!(sign_in(&[("octocat", 7)]).has_member(&before));
        let table: PreviewSignIn =
            serde_json::from_str(r#"{"url":"u","key":"k","members":["octocat"]}"#).unwrap();
        assert!(table.has_member(&grant()));
    }

    #[test]
    fn reads_back_only_what_its_check_accepts() {
        let text = grant().encode(|json| json.iter().rev().copied().collect());
        let reversed = |json: &[u8], sig: &[u8]| json.iter().rev().copied().collect::<Vec<_>>() == sig;
        assert_eq!(PreviewGrant::decode(&text, reversed), Some(grant()));
        assert_eq!(PreviewGrant::decode(&text, |_, _| false), None);
        assert_eq!(PreviewGrant::decode("zz.00", |_, _| true), None);
        assert_eq!(PreviewGrant::decode("no-dot", |_, _| true), None);
    }
}
