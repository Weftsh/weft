//! Marketplace errors.

use weft_domain::BucketError;
use weft_domain::marketplace::{MarketplaceName, MarketplaceNameError, TemplateIdError};
use weft_ports::MarketplaceStoreError;

use crate::env_vars::EnvVarError;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum MarketplaceError {
    #[error("{0}")]
    BadName(#[from] MarketplaceNameError),
    #[error("{0}")]
    BadTemplate(#[from] TemplateIdError),
    #[error("{0}")]
    Bucket(#[from] BucketError),
    #[error("the catalog has no template `{0}`")]
    UnknownTemplate(String),
    #[error("`{0}` is listed as coming soon: it cannot be provisioned yet")]
    ComingSoon(String),
    #[error("the team already has a marketplace service named {0}")]
    NameTaken(MarketplaceName),
    #[error("a team has at most {} marketplace services", weft_domain::marketplace::MAX_SERVICES)]
    TooMany,
    #[error("the team has no marketplace service named {0}")]
    NoService(String),
    #[error("the team has no project named {0}")]
    NoProject(String),
    #[error("`{0}` is not an environment: use production, preview, or both")]
    BadTarget(String),
    #[error("BYO-S3 backup is not available for `{0}`")]
    NoBackup(String),
    #[error("configure BYO-S3 backup on `{0}` before backing up or restoring")]
    BackupNotConfigured(String),
    #[error("the team has no backup `{0}` for that service")]
    NoBackupRecord(String),
    #[error("backup `{0}` is not complete yet")]
    BackupNotReady(String),
    #[error("{0}")]
    Env(#[from] EnvVarError),
    #[error("the service password does not open: was WEFT_SECRET_KEY changed?")]
    Sealed,
    #[error("marketplace is unavailable right now: {0}")]
    Unavailable(String),
}

impl From<MarketplaceStoreError> for MarketplaceError {
    fn from(error: MarketplaceStoreError) -> Self {
        match error {
            MarketplaceStoreError::NameTaken(name) => Self::NameTaken(name),
            MarketplaceStoreError::TooMany => Self::TooMany,
            MarketplaceStoreError::Unavailable(detail) => Self::Unavailable(detail),
        }
    }
}
