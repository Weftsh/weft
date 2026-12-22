//! Expiring share links (decision 0020): for reviewers without GitHub, signed by the control plane with the
//! same key as preview grants, good for one project's previews until they run out. A link is a different
//! shape from a grant (`kind`), so neither can be read as the other. Each link carries the id of the record the
//! control plane keeps of it, so the team sees it and can revoke it alone (decision 0186).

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
    /// `shl_…`, the record the control plane keeps of it (decision 0186); none in a link made before records.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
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
#[serde(deny_unknown_fields)]
pub struct CreateShareLink {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub branch: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub days: Option<String>,
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct ShareLinkView {
    pub url: String,
    pub expires_at: u64,
    /// The id it is listed and revoked by (decision 0186).
    #[serde(default)]
    pub id: String,
}

/// Never the link: whoever holds it sees the preview.
impl std::fmt::Debug for ShareLinkView {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ShareLinkView")
            .field("id", &self.id)
            .field("expires_at", &self.expires_at)
            .finish_non_exhaustive()
    }
}

/// One link the team made, as `share_links.list` shows it: never the link itself, which only its maker was shown.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct ShareLinkRecordView {
    pub id: String,
    /// The branch whose preview it opens.
    pub branch: String,
    /// Who made it, as the activity log names them.
    pub made_by: String,
    pub made_at: u64,
    pub expires_at: u64,
    /// Who revoked it, as the activity log names them, when someone did.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub revoked_by: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub revoked_at: Option<u64>,
}

/// A project's links that have not run out, newest first.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct ShareLinkList {
    pub links: Vec<ShareLinkRecordView>,
}

/// A link once revoked: the revocation that stands, and whether this request was it (`false` when it already was).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct ShareLinkRevoked {
    pub link: ShareLinkRecordView,
    pub revoked_now: bool,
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
            id: Some("shl_1".to_owned()),
        };
        let text = link.encode(|_| vec![1]);
        assert_eq!(ShareLink::decode(&text, |_, _| true), Some(link));
        assert_eq!(PreviewGrant::decode(&text, |_, _| true), None);
        let grant = PreviewGrant {
            host: "h".to_owned(),
            project: "prj_1".to_owned(),
            login: "octocat".to_owned(),
            github_id: None,
            groups: crate::NamedGroups::default(),
            issued_at: 1,
            expires_at: 2,
            challenge: "c".to_owned(),
        };
        assert_eq!(ShareLink::decode(&grant.encode(|_| vec![1]), |_, _| true), None);
        let forged = ShareLink {
            kind: "grant".to_owned(),
            project: "prj_1".to_owned(),
            issued_at: 1,
            expires_at: 2,
            id: None,
        };
        assert_eq!(ShareLink::decode(&forged.encode(|_| vec![1]), |_, _| true), None);
    }

    #[test]
    fn reads_a_link_made_before_records_as_one_with_no_id() {
        let before = br#"{"kind":"share-link","project":"prj_1","issued_at":1,"expires_at":2}"#;
        let text = format!("{}.{}", hex(before), hex(&[1]));
        let link = ShareLink::decode(&text, |_, _| true).unwrap();
        assert_eq!((link.project.as_str(), link.id), ("prj_1", None));
    }
}
