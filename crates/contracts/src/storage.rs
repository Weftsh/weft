//! A team's own bucket on the wire (decision 0046).

use serde::{Deserialize, Serialize};

/// `storage.connect`'s input. The secret is read from `AWS_SECRET_ACCESS_KEY` by the CLI, never from a flag.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(deny_unknown_fields)]
pub struct ConnectStorage {
    pub endpoint: String,
    pub region: String,
    pub bucket: String,
    /// `weft` when left out; empty for the bucket's root.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prefix: Option<String>,
    pub access_key_id: String,
    pub secret_access_key: String,
}

impl std::fmt::Debug for ConnectStorage {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ConnectStorage").field("bucket", &self.bucket).finish_non_exhaustive()
    }
}

/// A connected bucket, never its secret.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct StorageView {
    pub endpoint: String,
    pub region: String,
    pub bucket: String,
    pub prefix: String,
    pub access_key_id: String,
    /// When it was connected, in milliseconds since the epoch.
    pub connected_at: u64,
}

/// `storage.show` and `storage.disconnect`: the team's bucket, or none (every server keeps its objects on disk).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct StorageStatus {
    pub bucket: Option<StorageView>,
    /// The team's servers the bucket does not answer (decision 0169), each online: the bucket is degraded while any
    /// is listed, and builds made there wait on its disk until it answers. Empty with no bucket.
    #[serde(default)]
    pub degraded: Vec<BucketUnanswered>,
}

/// A server the team's bucket has stopped answering (decision 0169).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct BucketUnanswered {
    pub server: String,
    /// When it first said so, in milliseconds since the epoch, by the control plane's clock.
    pub since: u64,
    /// How long ago that was, by the same clock, as it answered.
    pub for_seconds: u64,
    /// Why, as its last call to the bucket failed.
    pub why: String,
}

/// `storage.policy`: what the key Weft is given needs, and nothing more.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct StoragePolicy {
    pub bucket: String,
    pub prefix: String,
    /// The IAM policy as JSON text, for AWS S3 and MinIO.
    pub iam: String,
    /// The same key on providers that scope keys their own way: R2, Spaces, B2.
    pub elsewhere: Vec<String>,
}

/// What an agent is handed for its team's bucket (`GET /v1/agent/storage`): where it is, under which prefix, and
/// the key that opens it. `None` keeps everything on the server's disk.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct AgentStorage {
    pub bucket: Option<AgentBucket>,
    /// The public keys (`ed25519:<hex>`) whose seals count (`seals`, decision 0227): this control plane's, and,
    /// while its secret key changes, the one before or after it. None from a control plane that seals nothing.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub keys: Vec<String>,
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct AgentBucket {
    pub endpoint: String,
    pub region: String,
    pub bucket: String,
    pub prefix: String,
    pub access_key_id: String,
    pub secret_access_key: String,
}

impl std::fmt::Debug for AgentStorage {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let bucket = self.bucket.as_ref().map(|b| (&b.endpoint, &b.bucket, &b.prefix));
        f.debug_struct("AgentStorage")
            .field("bucket", &bucket)
            .field("keys", &self.keys)
            .finish_non_exhaustive()
    }
}

impl std::fmt::Debug for AgentBucket {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AgentBucket").field("bucket", &self.bucket).finish_non_exhaustive()
    }
}
