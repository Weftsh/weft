//! Errors of a team's servers and the clouds they are made in, as responses (`failure`).

use weft_application::{CloudError, ConnectError, InstallError};
use weft_contracts::ErrorCode;
use weft_ports::{ProviderError, RemoteError};

use super::failure::Failure;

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
            | InstallError::SaidTooMuch { .. }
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
            | MoveError::OnlyBuildsHere { .. }
            | MoveError::Arriving { .. }
            | MoveError::Pinned { .. } => ErrorCode::Conflict,
            MoveError::BucketUnread | MoveError::Unavailable(_) => ErrorCode::Unavailable,
        };
        Self::new(code, error.to_string())
    }
}
