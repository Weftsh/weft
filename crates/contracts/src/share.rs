//! Expiring share links (decision 0020): for reviewers without GitHub, signed by the control plane with the
//! same key as preview grants, good for one project's previews until they run out. A link is a different
//! shape from a grant (`kind`), so neither can be read as the other.

use serde::{Deserialize, Serialize};

use crate::preview::{hex, unhex};

/// Where a preview host takes a share link, and the cookie it keeps it in.
pub const SHARE_PATH: &str = "/.weft/share";
pub const SHARE_COOKIE: &str = "weft_share";

/// The longest a link may last.
pub const LONGEST_SHARE_DAYS: u64 = 30;

/// What a share link says: this project's previews, until then.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct ShareLink {
    /// Always `share-link`.
    pub kind: String,
    pub project: String,
    /// Milliseconds since the Unix epoch.
    pub issued_at: u64,
    pub expires_at: u64,
}

impl ShareLink {
    pub const KIND: &str = "share-link";

    /// `<hex JSON>.<hex signature>`, signed over the JSON's bytes.
    pub fn encode(&self, sign: impl FnOnce(&[u8]) -> Vec<u8>) -> String {
        let json = serde_json::to_vec(self).unwrap_or_default();
        let signature = sign(&json);
        format!("{}.{}", hex(&json), hex(&signature))
    }

    /// The link, if `verify` accepts its signature and it reads back as a share link.
    pub fn decode(text: &str, verify: impl FnOnce(&[u8], &[u8]) -> bool) -> Option<Self> {
        let (json, signature) = text.split_once('.')?;
        let (json, signature) = (unhex(json)?, unhex(signature)?);
        if !verify(&json, &signature) {
            return None;
        }
        serde_json::from_slice::<Self>(&json).ok().filter(|link| link.kind == Self::KIND)
    }
}

/// A link to one branch's preview, `main`'s unless another is named, lasting `days` (7 unless said).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct CreateShareLink {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub branch: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub days: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct ShareLinkView {
    pub url: String,
    pub expires_at: u64,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::PreviewGrant;

    #[test]
    fn is_never_read_as_a_grant_nor_a_grant_as_it() {
        let link = ShareLink {
            kind: ShareLink::KIND.to_owned(),
            project: "prj_1".to_owned(),
            issued_at: 1,
            expires_at: 2,
        };
        let text = link.encode(|_| vec![1]);
        assert_eq!(ShareLink::decode(&text, |_, _| true), Some(link));
        assert_eq!(PreviewGrant::decode(&text, |_, _| true), None);
        let grant = PreviewGrant {
            host: "h".to_owned(),
            project: "prj_1".to_owned(),
            login: "octocat".to_owned(),
            orgs: Vec::new(),
            teams: Vec::new(),
            issued_at: 1,
            expires_at: 2,
            challenge: "c".to_owned(),
        };
        assert_eq!(ShareLink::decode(&grant.encode(|_| vec![1]), |_, _| true), None);
        let forged =
            ShareLink { kind: "grant".to_owned(), project: "prj_1".to_owned(), issued_at: 1, expires_at: 2 };
        assert_eq!(ShareLink::decode(&forged.encode(|_| vec![1]), |_, _| true), None);
    }
}
