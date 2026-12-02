//! Preview sign-in on the wire (decision 0014): the grant the control plane signs, how a router reaches
//! sign-in, and the cookies and path both sides use.

use serde::{Deserialize, Serialize};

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
    /// The GitHub login, lowercase, with the organisations and teams GitHub listed at sign-in.
    pub login: String,
    pub orgs: Vec<String>,
    pub teams: Vec<String>,
    /// Milliseconds since the Unix epoch.
    pub issued_at: u64,
    pub expires_at: u64,
    pub challenge: String,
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
}

#[cfg(test)]
mod tests {
    use super::*;

    fn grant() -> PreviewGrant {
        PreviewGrant {
            host: "main--shop.preview.test".to_owned(),
            project: "prj_1".to_owned(),
            login: "octocat".to_owned(),
            orgs: vec!["acme".to_owned()],
            teams: Vec::new(),
            issued_at: 1,
            expires_at: 2,
            challenge: "sha256:00".to_owned(),
        }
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
