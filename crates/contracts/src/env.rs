//! Environment variables on the wire. A listing never carries values; only `env pull` does.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// The body of `env.set`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SetEnv {
    pub value: String,
    /// `production`, `preview`, both comma-separated, or `all`; absent means both.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub environments: Option<String>,
}

/// One variable: which environments have a value. Never the value.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EnvVarView {
    pub name: String,
    pub environments: Vec<String>,
    /// Milliseconds since the Unix epoch.
    pub updated_at: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EnvList {
    pub variables: Vec<EnvVarView>,
}

/// What `env.set` and `env.unset` did.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EnvChanged {
    pub name: String,
    /// The environments set; empty after an unset.
    pub environments: Vec<String>,
    /// For an unset: whether the variable was there.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub removed: Option<bool>,
}

/// Every value of one environment, as `env pull` prints them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EnvValues {
    pub environment: String,
    pub values: BTreeMap<String, String>,
}
