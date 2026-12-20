//! Environment variables on the wire. A listing never carries values; only `env pull` does.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// The body of `env.set`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct SetEnv {
    pub value: String,
    /// `production`, `preview`, both comma-separated, `both` or `all`; absent means both.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub environments: Option<String>,
    /// Say what would change, with the same checks, and change nothing.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub dry_run: bool,
    /// Change the variable only: what runs keeps the values it was built with until its next deploy.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub no_redeploy: bool,
}

/// The query of `env.unset`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct UnsetEnv {
    /// Say whether anything would be removed, and remove nothing.
    #[serde(default)]
    pub dry_run: bool,
    /// Remove the variable only: what runs keeps it until its next deploy.
    #[serde(default)]
    pub no_redeploy: bool,
}

/// One variable: which environments have a value. Never the value.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct EnvVarView {
    pub name: String,
    pub environments: Vec<String>,
    /// Milliseconds since the Unix epoch.
    pub updated_at: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct EnvList {
    pub variables: Vec<EnvVarView>,
}

/// What `env.set` and `env.unset` did, or in a dry run would do.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct EnvChanged {
    pub name: String,
    /// The environments set; empty after an unset.
    pub environments: Vec<String>,
    /// Of those, the environments that had a value already, which the new one replaces.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub replaced: Vec<String>,
    /// For an unset: whether the variable was there.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub removed: Option<bool>,
    /// Whether this is what a dry run would have done: nothing was changed.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub dry_run: bool,
    /// The deploys the change started (in a dry run, would start) so that what runs takes it: each environment it
    /// touched, built again at the commit it runs (decision 0109).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub redeploys: Vec<RedeployView>,
    /// What still runs on the old values, each with why and what to do.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub kept: Vec<String>,
}

/// One deploy a change to a variable started: an environment built again at the commit it runs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct RedeployView {
    /// `production` or `preview`.
    pub environment: String,
    pub branch: String,
    pub commit: String,
    /// The deployment made for it; absent in a dry run.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub deployment: Option<String>,
    /// Where it answers once it is built.
    pub url: String,
}

/// Every value of one environment, as `env pull` prints them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct EnvValues {
    pub environment: String,
    pub values: BTreeMap<String, String>,
}
