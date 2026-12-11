//! Errors on the wire: one code, which the API maps to an HTTP status and the CLI to an exit code.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum ErrorCode {
    InvalidInput,
    Unauthorized,
    /// A token that is valid but does not reach what was asked (an agent token's scope, decision 0030).
    Forbidden,
    NotFound,
    Conflict,
    Unavailable,
    Internal,
    /// What was asked needs the hosted plan: a build once the team's first app is live, or a third server
    /// (decision 0087).
    BillingRequired,
    /// Too many requests: the team added as many projects or servers in the last 24 hours as the control plane allows
    /// in a day (decision 0088), or one token or address asked more than the API's rate allows (decision 0184).
    RateLimited,
}

impl ErrorCode {
    pub const fn http_status(self) -> u16 {
        match self {
            Self::InvalidInput => 400,
            Self::Unauthorized => 401,
            Self::Forbidden => 403,
            Self::NotFound => 404,
            Self::Conflict => 409,
            Self::Unavailable => 503,
            Self::Internal => 500,
            Self::BillingRequired => 402,
            Self::RateLimited => 429,
        }
    }

    /// Meaningful exit codes for scripts and agents: 0 is success, 2 is a usage error (clap's own).
    pub const fn exit_code(self) -> i32 {
        match self {
            Self::Internal => 1,
            Self::InvalidInput => 3,
            // A token refused, or one that does not reach this: either way, a token is the problem.
            Self::Unauthorized | Self::Forbidden => 4,
            Self::NotFound => 5,
            Self::Conflict => 6,
            Self::Unavailable => 7,
            Self::BillingRequired => 8,
            Self::RateLimited => 9,
        }
    }
}

/// The body of every error response.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct ApiError {
    pub code: ErrorCode,
    pub message: String,
}

impl ApiError {
    pub fn new(code: ErrorCode, message: impl Into<String>) -> Self {
        Self { code, message: message.into() }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_codes_in_snake_case() {
        let error = ApiError::new(ErrorCode::NotFound, "no project called shop");
        let json = serde_json::to_string(&error).unwrap();
        assert_eq!(json, r#"{"code":"not_found","message":"no project called shop"}"#);
        assert_eq!(serde_json::from_str::<ApiError>(&json).unwrap(), error);
    }

    #[test]
    fn gives_every_code_its_own_exit_code() {
        let codes = [
            ErrorCode::InvalidInput,
            ErrorCode::Unauthorized,
            ErrorCode::NotFound,
            ErrorCode::Conflict,
            ErrorCode::Unavailable,
            ErrorCode::Internal,
            ErrorCode::BillingRequired,
            ErrorCode::RateLimited,
        ];
        let mut exits: Vec<i32> = codes.iter().map(|c| c.exit_code()).collect();
        exits.sort_unstable();
        exits.dedup();
        assert_eq!(exits.len(), codes.len());
        assert!(!exits.contains(&0) && !exits.contains(&2));
    }

    #[test]
    fn a_build_that_needs_the_plan_is_payment_required() {
        assert_eq!(ErrorCode::BillingRequired.http_status(), 402);
        assert_eq!(serde_json::to_string(&ErrorCode::BillingRequired).unwrap(), r#""billing_required""#);
    }

    #[test]
    fn a_team_past_its_daily_allowance_is_too_many_requests() {
        assert_eq!(ErrorCode::RateLimited.http_status(), 429);
        assert_eq!(ErrorCode::RateLimited.exit_code(), 9);
        assert_eq!(serde_json::to_string(&ErrorCode::RateLimited).unwrap(), r#""rate_limited""#);
    }
}
