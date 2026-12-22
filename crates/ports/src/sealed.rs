//! Every value the control plane keeps sealed, read a page at a time and sealed again where it is: how a change of
//! `WEFT_SECRET_KEY` moves each value under the new key (decision 0176, `specs/tla/SecretKey.tla`).

use std::future::Future;

use weft_domain::{BucketPlace, CloudKind, EnvName, EnvTarget, ProjectId, ServerId, TeamId};

/// The kinds of value kept sealed, each in a store of its own.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum SealedKind {
    /// A project's environment variables.
    Variables,
    /// The private halves of the keys Weft made to reach servers over SSH.
    SshKeys,
    /// Teams' tokens for their cloud accounts.
    CloudTokens,
    /// Teams' buckets' secret keys.
    BucketSecrets,
    /// The answers kept under idempotency keys, for a day.
    Answers,
    /// Teams' outbound webhook signing secrets (`whsec_…`, decision 0209).
    WebhookSecrets,
}

impl SealedKind {
    pub const ALL: [Self; 6] = [
        Self::Variables,
        Self::SshKeys,
        Self::CloudTokens,
        Self::BucketSecrets,
        Self::Answers,
        Self::WebhookSecrets,
    ];

    /// As the status says it.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Variables => "variables",
            Self::SshKeys => "ssh_keys",
            Self::CloudTokens => "cloud_tokens",
            Self::BucketSecrets => "bucket_secrets",
            Self::Answers => "answers",
            Self::WebhookSecrets => "webhook_secrets",
        }
    }
}

/// Where a sealed value is kept, which says what it was sealed for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SealedAt {
    Variable { project: ProjectId, name: EnvName, target: EnvTarget },
    SshKey { server: ServerId },
    CloudToken { team: TeamId, kind: CloudKind },
    BucketSecret { team: TeamId, place: BucketPlace, access_key: String },
    Answer { scope: String, key: String },
    WebhookSecret { team: TeamId, endpoint: String },
}

impl SealedAt {
    pub const fn kind(&self) -> SealedKind {
        match self {
            Self::Variable { .. } => SealedKind::Variables,
            Self::SshKey { .. } => SealedKind::SshKeys,
            Self::CloudToken { .. } => SealedKind::CloudTokens,
            Self::BucketSecret { .. } => SealedKind::BucketSecrets,
            Self::Answer { .. } => SealedKind::Answers,
            Self::WebhookSecret { .. } => SealedKind::WebhookSecrets,
        }
    }
}

/// One sealed value, where it is kept.
#[derive(Clone, PartialEq, Eq)]
pub struct SealedValue {
    pub at: SealedAt,
    pub sealed: Vec<u8>,
}

impl std::fmt::Debug for SealedValue {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SealedValue").field("at", &self.at).field("sealed", &self.sealed.len()).finish()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum SealedStoreError {
    #[error("the store of sealed values is unavailable: {0}")]
    Unavailable(String),
}

/// The sealed values a store keeps.
///
/// - `sealed` gives up to `limit` values of `kind`, in an order of the store's own that holds from call to call,
///   starting after the one at `after` (from the first when `None`). A store gives none of a kind it does not keep.
/// - `reseal` puts `now` where `value` is, only if it still holds exactly `value.sealed`, and says whether it did:
///   a value changed or removed since it was read keeps its change, so sealing again never loses a write.
/// - Nothing else of the value's row changes.
pub trait SealedValues: Send + Sync {
    fn sealed(
        &self,
        kind: SealedKind,
        after: Option<&SealedAt>,
        limit: usize,
    ) -> impl Future<Output = Result<Vec<SealedValue>, SealedStoreError>> + Send;

    fn reseal(
        &self,
        value: &SealedValue,
        now: &[u8],
    ) -> impl Future<Output = Result<bool, SealedStoreError>> + Send;
}
