//! Blobs on the wire (decision 0058): a project's files in its team's own bucket, put and fetched by URLs the control
//! plane signs, and listed by path with their sizes.

use serde::{Deserialize, Serialize};

/// The body of `blobs.upload`: where in the project the file goes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(deny_unknown_fields)]
pub struct UploadBlob {
    pub path: String,
}

/// The query of `blobs.url`: which file, and for how many seconds the URL lasts.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(deny_unknown_fields)]
pub struct BlobUrlQuery {
    pub path: String,
    /// Seconds, as text: a query string carries nothing else.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expires: Option<String>,
}

/// The query of `blobs.list`: the start of the paths to list.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(deny_unknown_fields)]
pub struct BlobListQuery {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prefix: Option<String>,
}

/// The query of `blobs.delete`: which file.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(deny_unknown_fields)]
pub struct BlobPathQuery {
    pub path: String,
}

/// A URL signed for one method on one file: anyone holding it may `PUT` (or `GET`) that file, and nothing else,
/// until `expires_at`. The URL is the credential, so `{:?}` never shows it.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct SignedBlob {
    pub project: String,
    pub path: String,
    /// `PUT` or `GET`.
    pub method: String,
    pub url: String,
    /// When it stops working, in milliseconds since the Unix epoch.
    pub expires_at: u64,
}

impl std::fmt::Debug for SignedBlob {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SignedBlob")
            .field("project", &self.project)
            .field("path", &self.path)
            .field("method", &self.method)
            .field("expires_at", &self.expires_at)
            .finish_non_exhaustive()
    }
}

/// A file, as a listing shows it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct BlobView {
    pub path: String,
    /// Its size in bytes.
    pub size: u64,
    /// When it was last written, in milliseconds since the Unix epoch, when the bucket says.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub modified: Option<u64>,
}

/// The first files under a prefix, by path, and whether more matched than are shown.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct BlobList {
    pub project: String,
    pub prefix: String,
    pub blobs: Vec<BlobView>,
    pub more: bool,
}

/// What `blobs.delete` did: the file at `path` is gone, whether or not it was there.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct BlobRemoved {
    pub project: String,
    pub path: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn never_shows_a_signed_url_in_debug_output() {
        let signed = SignedBlob {
            project: "shop".to_owned(),
            path: "a.txt".to_owned(),
            method: "GET".to_owned(),
            url: "https://bucket.example/a.txt?X-Amz-Signature=abc".to_owned(),
            expires_at: 1,
        };
        let shown = format!("{signed:?}");
        assert!(!shown.contains("X-Amz-Signature") && shown.contains("a.txt"), "{shown}");
    }
}
