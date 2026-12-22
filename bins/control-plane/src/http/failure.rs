//! Errors as responses: the status from the code, and the `ApiError` body every client reads.

use axum::Json;
use axum::extract::rejection::{JsonRejection, QueryRejection};
use axum::http::StatusCode;
use axum::http::header::{HeaderValue, RETRY_AFTER};
use axum::response::{IntoResponse, Response};
use weft_application::{
    AccountError, BuildError, BypassError, CloudError, ConnectError, DeployError, DomainsError, EnvVarError,
    InstallError, JobsError, LogsError, MarketplaceError, MetricsError, NetworksError, ProjectError,
    StorageError,
};
use weft_contracts::{ApiError, ErrorCode};
use weft_domain::AliasError;
use weft_ports::{
    BackgroundJobError, BypassStoreError, JobQueueError, ProviderError, RemoteError, ShareLinkStoreError,
};

/// What went wrong, and in how many seconds to ask again where that is known.
#[derive(Debug)]
pub(crate) struct Failure(ApiError, Option<u64>);

impl Failure {
    pub(crate) fn new(code: ErrorCode, message: impl Into<String>) -> Self {
        Self(ApiError::new(code, message), None)
    }

    /// Too many at once: nothing of it ran, and it may be asked again in a second. A server's agent does so by itself
    /// (decision 0184).
    pub(crate) fn busy(message: impl Into<String>) -> Self {
        Self(ApiError::new(ErrorCode::RateLimited, message), Some(1))
    }

    /// What it says, as a client reads it.
    pub(crate) fn message(&self) -> &str {
        &self.0.message
    }
}

impl From<QueryRejection> for Failure {
    fn from(rejection: QueryRejection) -> Self {
        Self::new(ErrorCode::InvalidInput, rejection.body_text())
    }
}

impl From<JsonRejection> for Failure {
    fn from(rejection: JsonRejection) -> Self {
        Self::new(ErrorCode::InvalidInput, rejection.body_text())
    }
}

impl From<ConnectError> for Failure {
    fn from(error: ConnectError) -> Self {
        let code = match &error {
            ConnectError::InvalidTarget(_) => ErrorCode::InvalidInput,
            ConnectError::NeedsPlan(_) => ErrorCode::BillingRequired,
            ConnectError::NotFound(_) => ErrorCode::NotFound,
            ConnectError::Unavailable(_) => ErrorCode::Unavailable,
        };
        Self::new(code, error.to_string())
    }
}

impl From<weft_application::KeyError> for Failure {
    fn from(error: weft_application::KeyError) -> Self {
        use weft_application::KeyError;
        let code = match &error {
            KeyError::Connect(inner) => return inner.clone().into(),
            // A person has to look: the server, or another change to the key, stood in the way.
            KeyError::OldKeyRefused { .. }
            | KeyError::NewKeyRefused { .. }
            | KeyError::Changed(_)
            | KeyError::Remote { why: RemoteError::HostKeyChanged { .. }, .. } => ErrorCode::Conflict,
            KeyError::Remote { .. } | KeyError::KeyDoesNotOpen => ErrorCode::Unavailable,
        };
        Self::new(code, error.to_string())
    }
}

impl From<weft_application::RemoveError> for Failure {
    fn from(error: weft_application::RemoveError) -> Self {
        use weft_application::RemoveError;
        let code = match &error {
            RemoveError::NotFound(_) => ErrorCode::NotFound,
            RemoveError::AlreadyRemoved(_)
            | RemoveError::MadeInCloud { .. }
            | RemoveError::RunsApps { .. } => ErrorCode::Conflict,
            RemoveError::Servers(_) => ErrorCode::Unavailable,
        };
        Self::new(code, error.to_string())
    }
}

impl From<InstallError> for Failure {
    fn from(error: InstallError) -> Self {
        let code = match &error {
            InstallError::Connect(inner) => return inner.clone().into(),
            // The server is not ready for Weft: what to change on it is in the message.
            InstallError::Unfit(_)
            | InstallError::NoKey(_)
            | InstallError::Remote(
                RemoteError::KeyRefused(_)
                | RemoteError::PasswordRefused(_)
                | RemoteError::HostKeyChanged { .. },
            ) => ErrorCode::Conflict,
            InstallError::Remote(_)
            | InstallError::ScriptFailed { .. }
            | InstallError::TimedOut { .. }
            | InstallError::Unsafe(_)
            | InstallError::KeyDoesNotOpen => ErrorCode::Unavailable,
        };
        Self::new(code, error.to_string())
    }
}

impl From<CloudError> for Failure {
    fn from(error: CloudError) -> Self {
        let code = match &error {
            CloudError::InvalidRegion(_)
            | CloudError::NoSuchRegion { .. }
            | CloudError::TokenRefused { .. }
            | CloudError::InvalidLimit(_)
            | CloudError::InvalidSize(_)
            | CloudError::NoSuchSize { .. }
            | CloudError::Provider(ProviderError::Refused(_) | ProviderError::Rejected(_)) => {
                ErrorCode::InvalidInput
            }
            CloudError::NeedsPlan(_) => ErrorCode::BillingRequired,
            CloudError::NotConnected(_)
            | CloudError::NoSuchServer(_)
            | CloudError::Provider(ProviderError::NotFound(_)) => ErrorCode::NotFound,
            CloudError::AtLimit { .. }
            | CloudError::AnotherAccount { .. }
            | CloudError::BelowServers { .. }
            | CloudError::HasServers(_)
            | CloudError::InEdge { .. }
            | CloudError::HoldsEdge { .. }
            | CloudError::NotSaidYet { .. }
            | CloudError::CallsInUnlisted { .. } => ErrorCode::Conflict,
            CloudError::Provider(ProviderError::Unavailable(_))
            | CloudError::Unsafe(_)
            | CloudError::TokenDoesNotOpen
            | CloudError::Unanswered { .. }
            | CloudError::Unavailable(_) => ErrorCode::Unavailable,
        };
        Self::new(code, error.to_string())
    }
}

impl From<StorageError> for Failure {
    fn from(error: StorageError) -> Self {
        let code = match &error {
            StorageError::Invalid(_) | StorageError::Unaddressable(_) | StorageError::Check(_) => {
                ErrorCode::InvalidInput
            }
            StorageError::Unavailable(_) | StorageError::Sealed => ErrorCode::Unavailable,
        };
        Self::new(code, error.to_string())
    }
}

impl From<AccountError> for Failure {
    fn from(error: AccountError) -> Self {
        let code = match &error {
            AccountError::InvalidLogin(_) | AccountError::Token(_) => ErrorCode::InvalidInput,
            AccountError::NotAMember(_) => ErrorCode::Unauthorized,
            AccountError::LastMember(_) => ErrorCode::Conflict,
            AccountError::AgentsCannotMakeTokens
            | AccountError::AppsCannotMakeTokens
            | AccountError::TooNew(_)
            | AccountError::Invited(_) => ErrorCode::Forbidden,
            AccountError::Unavailable(_) => ErrorCode::Unavailable,
        };
        Self::new(code, error.to_string())
    }
}

impl From<ProjectError> for Failure {
    fn from(error: ProjectError) -> Self {
        let code = match &error {
            ProjectError::InvalidName(_)
            | ProjectError::InvalidRepo(_)
            | ProjectError::InvalidRoot(_)
            | ProjectError::InvalidBranch(_)
            | ProjectError::InvalidGrantee(_)
            | ProjectError::TooManyGrantees
            | ProjectError::InvalidFreeze(_)
            | ProjectError::InvalidBuild(_)
            | ProjectError::InvalidRange(_)
            | ProjectError::Firewall(_) => ErrorCode::InvalidInput,
            ProjectError::NameTaken(_) => ErrorCode::Conflict,
            ProjectError::NotFound(_) => ErrorCode::NotFound,
            ProjectError::Unavailable(_) => ErrorCode::Unavailable,
        };
        Self::new(code, error.to_string())
    }
}

impl From<DeployError> for Failure {
    fn from(error: DeployError) -> Self {
        let code = match &error {
            DeployError::UnknownRevision(_) => ErrorCode::NotFound,
            DeployError::Ref(_) => ErrorCode::InvalidInput,
            DeployError::Alias(AliasError::Conflict { .. })
            | DeployError::Busy
            | DeployError::Unavailable(_) => ErrorCode::Unavailable,
            DeployError::Alias(_) | DeployError::Status(_) | DeployError::NotSmokeTested(_) => {
                ErrorCode::Conflict
            }
        };
        Self::new(code, error.to_string())
    }
}

impl From<BuildError> for Failure {
    fn from(error: BuildError) -> Self {
        match error {
            BuildError::Deploy(error) => error.into(),
            BuildError::Servers(error) => Self::new(ErrorCode::Unavailable, error.to_string()),
            BuildError::Busy => Self::busy(error.to_string()),
            BuildError::Queue(error) => {
                let code = match &error {
                    JobQueueError::UnknownJob(_) => ErrorCode::NotFound,
                    JobQueueError::Lease(_) | JobQueueError::Full(_) => ErrorCode::Conflict,
                    JobQueueError::Unavailable(_) => ErrorCode::Unavailable,
                };
                Self::new(code, error.to_string())
            }
        }
    }
}

impl From<EnvVarError> for Failure {
    fn from(error: EnvVarError) -> Self {
        let code = match &error {
            EnvVarError::Invalid(_) => ErrorCode::InvalidInput,
            EnvVarError::Unreadable(_) => ErrorCode::Internal,
            EnvVarError::OutOfReach(_) => ErrorCode::Forbidden,
            EnvVarError::Unavailable(_) => ErrorCode::Unavailable,
        };
        Self::new(code, error.to_string())
    }
}

impl From<DomainsError> for Failure {
    fn from(error: DomainsError) -> Self {
        let code = match &error {
            DomainsError::Invalid(_) => ErrorCode::InvalidInput,
            DomainsError::Taken { .. }
            | DomainsError::Unproven { .. }
            | DomainsError::TooMany(_)
            | DomainsError::Private(_) => ErrorCode::Conflict,
            DomainsError::ProofUnread { .. } | DomainsError::Unavailable(_) => ErrorCode::Unavailable,
        };
        Self::new(code, error.to_string())
    }
}

impl From<NetworksError> for Failure {
    fn from(error: NetworksError) -> Self {
        let code = match &error {
            NetworksError::Invalid(_) | NetworksError::TooMany => ErrorCode::InvalidInput,
            NetworksError::NameTaken(_) => ErrorCode::Conflict,
            NetworksError::NoNetwork(_) | NetworksError::NoProject(_) => ErrorCode::NotFound,
            NetworksError::Unavailable(_) => ErrorCode::Unavailable,
        };
        Self::new(code, error.to_string())
    }
}

impl From<MarketplaceError> for Failure {
    fn from(error: MarketplaceError) -> Self {
        let code = match &error {
            MarketplaceError::BadName(_)
            | MarketplaceError::BadTemplate(_)
            | MarketplaceError::Bucket(_)
            | MarketplaceError::Unaddressable(_)
            | MarketplaceError::Check(_)
            | MarketplaceError::Schedule(_)
            | MarketplaceError::ComingSoon(_)
            | MarketplaceError::TooMany
            | MarketplaceError::BadTarget(_)
            | MarketplaceError::NoBackup(_)
            | MarketplaceError::BackupNotConfigured(_)
            | MarketplaceError::CannotRestore { .. }
            | MarketplaceError::Env(_) => ErrorCode::InvalidInput,
            MarketplaceError::UnknownTemplate(_)
            | MarketplaceError::NoService(_)
            | MarketplaceError::NoProject(_)
            | MarketplaceError::NoBackupRecord(_) => ErrorCode::NotFound,
            MarketplaceError::NameTaken(_)
            | MarketplaceError::VariableOfTheTeam { .. }
            | MarketplaceError::VariableOfAnother { .. }
            | MarketplaceError::BackupOfAnother { .. }
            | MarketplaceError::NotNow { .. } => ErrorCode::Conflict,
            MarketplaceError::Sealed | MarketplaceError::Unavailable(_) => ErrorCode::Unavailable,
        };
        Self::new(code, error.to_string())
    }
}

impl From<BypassError> for Failure {
    fn from(error: BypassError) -> Self {
        let code = match &error {
            BypassError::UnknownScope(_) => ErrorCode::InvalidInput,
            BypassError::Store(BypassStoreError::Full(_)) => ErrorCode::Conflict,
            BypassError::Store(BypassStoreError::Unavailable(_)) => ErrorCode::Unavailable,
        };
        Self::new(code, error.to_string())
    }
}

impl From<ShareLinkStoreError> for Failure {
    fn from(error: ShareLinkStoreError) -> Self {
        let code = match &error {
            ShareLinkStoreError::Full(_) => ErrorCode::Conflict,
            ShareLinkStoreError::Unavailable(_) => ErrorCode::Unavailable,
        };
        Self::new(code, error.to_string())
    }
}

impl From<MetricsError> for Failure {
    fn from(error: MetricsError) -> Self {
        let code = match &error {
            MetricsError::TooMany => ErrorCode::InvalidInput,
            MetricsError::Store(_) => ErrorCode::Unavailable,
        };
        Self::new(code, error.to_string())
    }
}

impl From<LogsError> for Failure {
    fn from(error: LogsError) -> Self {
        let code = match &error {
            LogsError::TooMany => ErrorCode::InvalidInput,
            LogsError::Store(_) => ErrorCode::Unavailable,
        };
        Self::new(code, error.to_string())
    }
}

impl From<JobsError> for Failure {
    fn from(error: JobsError) -> Self {
        let code = match &error {
            JobsError::Input(_) | JobsError::Delay | JobsError::Attempts => ErrorCode::InvalidInput,
            JobsError::Store(BackgroundJobError::Full(_) | BackgroundJobError::NotHeld) => {
                ErrorCode::Conflict
            }
            JobsError::Store(BackgroundJobError::Unknown(_)) => ErrorCode::NotFound,
            JobsError::Store(BackgroundJobError::Unavailable(_)) => ErrorCode::Unavailable,
        };
        Self::new(code, error.to_string())
    }
}

impl From<weft_application::BlobsError> for Failure {
    fn from(error: weft_application::BlobsError) -> Self {
        use weft_application::BlobsError;
        let code = match &error {
            BlobsError::Storage(storage) => return storage.clone().into(),
            BlobsError::NoBucket => ErrorCode::Conflict,
            BlobsError::Invalid(_) => ErrorCode::InvalidInput,
            BlobsError::Store(_) => ErrorCode::Unavailable,
        };
        Self::new(code, error.to_string())
    }
}

impl IntoResponse for Failure {
    fn into_response(self) -> Response {
        let status =
            StatusCode::from_u16(self.0.code.http_status()).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
        // A refusal carries its words to the audit trail (decision 0190), which writes down why.
        let refused =
            (self.0.code == ErrorCode::Forbidden).then(|| crate::audit::Refused(self.0.message.clone()));
        let mut response = (status, Json(self.0)).into_response();
        if let Some(seconds) = self.1 {
            response.headers_mut().insert(RETRY_AFTER, HeaderValue::from(seconds));
        }
        if let Some(refused) = refused {
            response.extensions_mut().insert(refused);
        }
        response
    }
}

impl From<weft_application::AutoscaleError> for Failure {
    fn from(error: weft_application::AutoscaleError) -> Self {
        use weft_application::AutoscaleError;
        match error {
            AutoscaleError::Clouds(error) => error.into(),
            AutoscaleError::RunsApps { .. } => Self::new(ErrorCode::Conflict, error.to_string()),
            AutoscaleError::Moving(error) => error.into(),
            other => Self::new(ErrorCode::Unavailable, other.to_string()),
        }
    }
}

impl From<weft_application::MoveError> for Failure {
    fn from(error: weft_application::MoveError) -> Self {
        use weft_application::MoveError;
        let code = match &error {
            MoveError::NotFound(_) => ErrorCode::NotFound,
            MoveError::Removed(_)
            | MoveError::FitsNowhere { .. }
            | MoveError::Arriving { .. }
            | MoveError::Pinned { .. } => ErrorCode::Conflict,
            MoveError::Unavailable(_) => ErrorCode::Unavailable,
        };
        Self::new(code, error.to_string())
    }
}
