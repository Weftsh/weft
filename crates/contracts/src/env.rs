//! Environment variables on the wire. A listing never carries values; only `env.pull` opens them for a
//! CLI `.env` file. The dashboard stays write-only: inline edit, same-team copy (names only), and
//! split-channel encrypted export (decision 0200).

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// The body of `env.set`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(deny_unknown_fields)]
pub struct SetEnv {
    /// The value for every environment named. Empty, where the variable has one already: each environment named keeps
    /// its own, and one that has none takes the other's, which for a token held to previews production's is not.
    pub value: String,
    /// `production`, `preview`, both comma-separated, `both` or `all`; absent means both.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub environments: Option<String>,
    /// Take the variable's value away from every environment not named, so it applies where it is named only.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub only: bool,
    /// Say what would change, with the same checks, and change nothing.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub dry_run: bool,
    /// Change the variable only: what runs keeps the values it was built with until its next deploy.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub no_redeploy: bool,
}

/// The query of `env.unset`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(deny_unknown_fields)]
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
    /// Of the environments set, those that keep the value they had: no new one was given.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub unchanged: Vec<String>,
    /// The environments whose value was taken away, as the change was for the others only.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub removed_from: Vec<String>,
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

/// The body of `env.copy_from`: copy sealed variables from another project on the same team.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(deny_unknown_fields)]
pub struct CopyEnv {
    /// The source project's name on this team.
    pub from: String,
    /// `production` or `preview`: which environment to copy from (and into).
    pub environment: String,
    /// Names to copy, comma-separated; absent or empty means every variable in that environment.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub keys: Option<String>,
    /// When true, replace names the target already has; when false, skip them.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub overwrite: bool,
    /// Say which names would be copied, overwritten or skipped, and change nothing.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub dry_run: bool,
    /// Copy only: what runs keeps its values until its next deploy.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub no_redeploy: bool,
}

/// What `env.copy_from` did, or would do: names only, never values.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct EnvCopied {
    pub from: String,
    pub environment: String,
    /// Names written that the target did not have.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub copied: Vec<String>,
    /// Names replaced because `overwrite` was true.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub overwritten: Vec<String>,
    /// Names left alone because they already existed and `overwrite` was false.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub skipped: Vec<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub dry_run: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub redeploys: Vec<RedeployView>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub kept: Vec<String>,
}

/// The body of `env.export`: email an encrypted `.env` for one environment (decision 0200).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(deny_unknown_fields)]
pub struct ExportEnv {
    /// `production` or `preview`.
    pub environment: String,
}

/// What `env.export` answered: the one-time key and where the ciphertext was mailed — never the blob or values.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct EnvExported {
    /// One-time passphrase: shown once, never stored or emailed.
    pub key: String,
    /// Copy-pasteable OpenSSL decrypt one-liner.
    pub decrypt_command: String,
    /// Confirmed alert address that received the ciphertext, with the local part masked.
    pub sent_to_masked_email: String,
    pub variable_count: u32,
    /// Suggested filename for the emailed ciphertext (for the decrypt command).
    pub filename: String,
}
