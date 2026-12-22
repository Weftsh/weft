//! A folder uploaded to deploy (decision 0096): `uploads.create`'s input and answer, the route its archive is sent
//! to when the control plane keeps it, and what the build of a deploy from it is handed.

use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;

use crate::operations::Method;

/// Where a folder's archive is sent when the control plane keeps it, with the caller's own token. Not an operation:
/// `uploads.create` hands it out.
pub const SEND_ROUTE: (Method, &str) = (Method::Put, "/v1/projects/{name}/uploads/{id}");

/// Where a server fetches the archive the control plane keeps, with its own key or the agents' token.
pub const FETCH_ROUTE: (Method, &str) = (Method::Get, "/v1/agent/uploads/{id}");

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(deny_unknown_fields)]
pub struct CreateUpload {
    /// The archive's size in bytes: a number, or its digits as text, as the CLI and MCP send every input.
    #[serde(deserialize_with = "size")]
    pub bytes: u64,
    /// Its SHA-256, 64 lowercase hex digits.
    pub sha256: String,
}

/// A size in bytes, as a number or as its digits.
fn size<'de, D: Deserializer<'de>>(deserializer: D) -> Result<u64, D::Error> {
    match Value::deserialize(deserializer)? {
        Value::Number(number) => number.as_u64(),
        Value::String(text) => text.trim().parse().ok(),
        _ => None,
    }
    .ok_or_else(|| serde::de::Error::custom("expected a size in bytes"))
}

/// An upload, and where to send its archive.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct UploadView {
    /// `upl_…`: what `deploy` names in place of a commit.
    pub id: String,
    pub project: String,
    /// `bucket`, the team's own; or `control-plane`, for a team with none.
    pub place: String,
    /// Always `PUT`.
    pub method: String,
    /// Where to send it: a URL signed for the team's bucket, sent as it is; or a path on the control plane, sent with
    /// the same token as this request.
    pub url: String,
    pub bytes: u64,
    /// When `url` stops taking it, in milliseconds since the epoch.
    pub expires_at: u64,
}

/// Never where to send it: a signed URL is a credential.
impl std::fmt::Debug for UploadView {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("UploadView")
            .field("id", &self.id)
            .field("project", &self.project)
            .field("place", &self.place)
            .field("bytes", &self.bytes)
            .field("expires_at", &self.expires_at)
            .finish_non_exhaustive()
    }
}

/// An archive the control plane took whole.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct UploadReceived {
    pub id: String,
    pub bytes: u64,
}

/// The folder a build is of, in place of a clone: where to fetch its archive, and what to check it against.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct FolderArchive {
    /// A URL signed for an hour of the team's bucket, or a path on the control plane fetched with the agent's own
    /// credential. `Debug` never shows it: a signed URL is a credential.
    pub url: String,
    pub bytes: u64,
    pub sha256: String,
}

impl std::fmt::Debug for FolderArchive {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let url = if self.url.starts_with('/') { self.url.as_str() } else { "<signed>" };
        f.debug_struct("FolderArchive")
            .field("url", &url)
            .field("bytes", &self.bytes)
            .field("sha256", &self.sha256)
            .finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn takes_a_size_as_a_number_or_as_its_digits() {
        let read = |body: &str| serde_json::from_str::<CreateUpload>(body).map(|input| input.bytes).ok();
        assert_eq!(read(r#"{"bytes": 2048, "sha256": "a"}"#), Some(2048));
        assert_eq!(read(r#"{"bytes": "2048", "sha256": "a"}"#), Some(2048));
        assert_eq!(read(r#"{"bytes": "-1", "sha256": "a"}"#), None);
        assert_eq!(read(r#"{"bytes": 1.5, "sha256": "a"}"#), None);
        assert_eq!(read(r#"{"bytes": true, "sha256": "a"}"#), None);
    }

    #[test]
    fn never_shows_a_signed_url_in_debug_output() {
        let signed = FolderArchive {
            url: "https://acme.s3.example/uploads/prj_1/upl_1.tar.gz?X-Amz-Signature=secret".to_owned(),
            bytes: 4,
            sha256: "0".repeat(64),
        };
        assert!(!format!("{signed:?}").contains("secret"));
        let held = FolderArchive { url: "/v1/agent/uploads/upl_1".to_owned(), ..signed };
        assert!(format!("{held:?}").contains("/v1/agent/uploads/upl_1"));
    }
}
