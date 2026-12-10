//! Who opened an app, as its server tells it (decision 0059): a JWT in `x-weft-identity`, signed with EdDSA by the
//! server's own identity key, whose public half every app process is given in `WEFT_IDENTITY_KEY` as a JWK.

use serde::{Deserialize, Serialize};

/// The header the router sends the app a signed-in visitor in, and drops from every visitor's request.
pub const IDENTITY_HEADER: &str = "x-weft-identity";
/// The variable every app process is given the server's public identity key in, as a JWK.
pub const IDENTITY_KEY_VARIABLE: &str = "WEFT_IDENTITY_KEY";
/// The server's identity key, in its data directory: 32 random bytes in hex, its owner's alone.
pub const IDENTITY_KEY_FILE: &str = "identity-key";
/// What `iss` says.
pub const IDENTITY_ISSUER: &str = "weft";
/// How long a header holds, in seconds.
pub const IDENTITY_SECONDS: u64 = 60;

/// What the header's JWT claims: who, for which host, from when until when (seconds since the Unix epoch).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VisitorClaims {
    pub iss: String,
    /// `github:<login>`.
    pub sub: String,
    /// The GitHub login, lowercase.
    pub login: String,
    /// The host the request came to: the only app the header is for.
    pub aud: String,
    pub iat: u64,
    pub exp: u64,
}

impl VisitorClaims {
    /// A person signed in with GitHub, at `host`, at `now` (milliseconds since the Unix epoch).
    #[must_use]
    pub fn github(login: &str, host: &str, now_ms: u64) -> Self {
        let iat = now_ms / 1000;
        Self {
            iss: IDENTITY_ISSUER.to_owned(),
            sub: format!("github:{login}"),
            login: login.to_owned(),
            aud: host.to_owned(),
            iat,
            exp: iat + IDENTITY_SECONDS,
        }
    }

    /// The JWT, signed by `sign` under the key `kid` names (`jwt::encode`).
    pub fn encode(&self, kid: &str, sign: impl FnOnce(&[u8]) -> Vec<u8>) -> String {
        crate::jwt::encode(self, kid, sign)
    }

    /// The `kid` and claims of a JWT `verify` accepts (`jwt::decode`); `exp` and `aud` are the reader's to judge.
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
    use weft_domain::base64url;

    /// A stand-in signature: the message reversed. Real keys are the crypto adapter's.
    fn sign(message: &[u8]) -> Vec<u8> {
        message.iter().rev().copied().collect()
    }

    fn verify(message: &[u8], signature: &[u8]) -> bool {
        sign(message) == signature
    }

    const NOW: u64 = 1_796_400_000_123;

    #[test]
    fn names_the_person_for_one_host_for_a_minute() {
        let claims = VisitorClaims::github("octocat", "main--shop.preview.test", NOW);
        assert_eq!(claims.sub, "github:octocat");
        assert_eq!((claims.iat, claims.exp), (1_796_400_000, 1_796_400_060));
        assert!(claims.holds("main--shop.preview.test", NOW + 59_000));
        assert!(!claims.holds("main--shop.preview.test", NOW + 60_000), "a minute later it is gone");
        assert!(!claims.holds("main--blog.preview.test", NOW), "another app's host");
    }

    #[test]
    fn reads_back_a_jwt_it_wrote_and_its_header_is_a_jwts() {
        let claims = VisitorClaims::github("octocat", "main--shop.preview.test", NOW);
        let token = claims.encode("abc123", sign);
        assert_eq!(VisitorClaims::decode(&token, verify), Some(("abc123".to_owned(), claims)));
        let header = base64url::decode(token.split('.').next().unwrap()).unwrap();
        assert_eq!(String::from_utf8(header).unwrap(), r#"{"alg":"EdDSA","kid":"abc123","typ":"JWT"}"#);
    }

    #[test]
    fn refuses_a_jwt_whose_claims_were_changed_or_whose_algorithm_is_none() {
        let token = VisitorClaims::github("octocat", "main--shop.preview.test", NOW).encode("k", sign);
        let parts: Vec<&str> = token.split('.').collect();
        let admin = VisitorClaims::github("admin", "main--shop.preview.test", NOW);
        let forged_claims = base64url::encode(&serde_json::to_vec(&admin).unwrap());
        let forged = format!("{}.{forged_claims}.{}", parts[0], parts[2]);
        assert_eq!(VisitorClaims::decode(&forged, verify), None);
        let none = base64url::encode(br#"{"alg":"none","kid":"k","typ":"JWT"}"#);
        let unsigned = format!("{none}.{forged_claims}.");
        assert_eq!(VisitorClaims::decode(&unsigned, |_, _| true), None, "alg none is never read");
        assert_eq!(VisitorClaims::decode(&format!("{token}.more"), verify), None);
    }
}
