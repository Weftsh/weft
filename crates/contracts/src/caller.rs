//! Which app called, as its server tells the app it called (decision 0167): a JWT in `x-weft-caller`, signed by the
//! server's identity key as `x-weft-identity` is (decision 0059), naming the caller as Vercel's OIDC tokens name a
//! deployment. The router drops any such header a visitor or a calling app sends, and puts its own on each call it
//! lets in by a network.

use serde::{Deserialize, Serialize};
use weft_domain::network::{Side, caller_subject};
use weft_domain::{ProjectSlug, TeamId};

use crate::{IDENTITY_ISSUER, IDENTITY_SECONDS};

/// The header the router tells an app who called it in.
pub const CALLER_HEADER: &str = "x-weft-caller";

/// What the header's JWT claims: which of the team's deployments called, for which host, from when until when
/// (seconds since the Unix epoch).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CallerClaims {
    pub iss: String,
    /// `team:<team>:project:<name>:environment:<production|preview>`.
    pub sub: String,
    /// The calling project's name.
    pub project: String,
    /// `production` or `preview`.
    pub environment: String,
    /// A preview's git branch, as it was pushed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub branch: Option<String>,
    /// The host the call is sent to the app at: the only app the header is for.
    pub aud: String,
    pub iat: u64,
    pub exp: u64,
}

impl CallerClaims {
    /// `project`'s `side` of `team` calling the app at `host`, at `now_ms` (milliseconds since the Unix epoch).
    #[must_use]
    pub fn new(team: &TeamId, project: &ProjectSlug, side: &Side, host: &str, now_ms: u64) -> Self {
        let iat = now_ms / 1000;
        Self {
            iss: IDENTITY_ISSUER.to_owned(),
            sub: caller_subject(team, project, side),
            project: project.to_string(),
            environment: side.environment().to_owned(),
            branch: side.branch().map(ToOwned::to_owned),
            aud: host.to_owned(),
            iat,
            exp: iat + IDENTITY_SECONDS,
        }
    }

    /// The JWT, signed by `sign` under the key `kid` names.
    pub fn encode(&self, kid: &str, sign: impl FnOnce(&[u8]) -> Vec<u8>) -> String {
        crate::jwt::encode(self, kid, sign)
    }

    /// The `kid` and claims of a JWT `verify` accepts; `exp` and `aud` are the reader's to judge (`holds`).
    pub fn decode(token: &str, verify: impl FnOnce(&[u8], &[u8]) -> bool) -> Option<(String, Self)> {
        crate::jwt::decode(token, verify)
    }

    /// Whether the claims hold at `now` (milliseconds since the Unix epoch) for `host`.
    #[must_use]
    pub fn holds(&self, host: &str, now_ms: u64) -> bool {
        let now = now_ms / 1000;
        self.iss == IDENTITY_ISSUER
            && self.aud.eq_ignore_ascii_case(host)
            && self.iat <= now
            && now < self.exp
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A stand-in signature: the message reversed. Real keys are the crypto adapter's.
    fn sign(message: &[u8]) -> Vec<u8> {
        message.iter().rev().copied().collect()
    }

    fn verify(message: &[u8], signature: &[u8]) -> bool {
        sign(message) == signature
    }

    const NOW: u64 = 1_796_400_000_123;

    fn team() -> TeamId {
        TeamId::parse("team_acme").unwrap()
    }

    #[test]
    fn names_a_preview_caller_as_vercel_names_a_deployment_for_one_host_for_a_minute() {
        let web = ProjectSlug::parse("web").unwrap();
        let side = Side::Preview("feature/login".to_owned());
        let claims = CallerClaims::new(&team(), &web, &side, "feature-login--api.preview.test", NOW);
        assert_eq!(claims.sub, "team:team_acme:project:web:environment:preview");
        assert_eq!(
            (claims.environment.as_str(), claims.branch.as_deref()),
            ("preview", Some("feature/login"))
        );
        assert!(claims.holds("feature-login--api.preview.test", NOW + 59_000));
        assert!(!claims.holds("feature-login--api.preview.test", NOW + 60_000), "a minute later it is gone");
        assert!(!claims.holds("api.weft.test", NOW), "another app's host");
    }

    #[test]
    fn reads_back_a_production_caller_it_wrote_with_no_branch() {
        let web = ProjectSlug::parse("web").unwrap();
        let claims = CallerClaims::new(&team(), &web, &Side::Production, "api.weft.test", NOW);
        let token = claims.encode("abc123", sign);
        assert!(!token.contains("branch") && claims.branch.is_none());
        assert_eq!(CallerClaims::decode(&token, verify), Some(("abc123".to_owned(), claims)));
    }

    #[test]
    fn refuses_a_caller_whose_claims_were_changed() {
        let web = ProjectSlug::parse("web").unwrap();
        let token =
            CallerClaims::new(&team(), &web, &Side::Production, "api.weft.test", NOW).encode("k", sign);
        let parts: Vec<&str> = token.split('.').collect();
        let admin = ProjectSlug::parse("admin").unwrap();
        let other = CallerClaims::new(&team(), &admin, &Side::Production, "api.weft.test", NOW);
        let forged_claims = weft_domain::base64url::encode(&serde_json::to_vec(&other).unwrap());
        assert_eq!(CallerClaims::decode(&format!("{}.{forged_claims}.{}", parts[0], parts[2]), verify), None);
    }
}
