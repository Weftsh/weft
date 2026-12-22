//! Where a change of the control plane's secret key stands (decision 0176), for its operator: which keys it holds,
//! and what is still under the key the change moves away from.

use serde::{Deserialize, Serialize};

/// `secret_key.status`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct SecretKeyView {
    /// `none` for a control plane started without a secret key, which keeps nothing past its own life; `settled` on
    /// one key; `accepting` the next key beside it (`WEFT_SECRET_KEY_NEXT`); `switched` to a new key, the one before
    /// still accepted (`WEFT_SECRET_KEY_BEFORE`).
    pub phase: String,
    /// The id of the key values are sealed and keys signed under.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key: Option<String>,
    /// The id of the next key, accepted beside it while accepting.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub next: Option<String>,
    /// The id of the key before, still accepted once switched.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub before: Option<String>,
    /// Each kind of sealed value any of which is under the key the change moves away from (its own while accepting,
    /// the one before once switched) or under no key held.
    #[serde(default)]
    pub values: Vec<SealedValues>,
    /// Once switched: the servers, offline ones too, that have not called in with a key signed under the new key.
    #[serde(default)]
    pub servers: Vec<ServerOnKeyBefore>,
    /// Once switched: the deployments in service whose app was given its key under the key before, or before the
    /// key each app is given was kept.
    #[serde(default)]
    pub deployments: Vec<DeploymentOnKeyBefore>,
    /// Switched, and nothing is left under the key before: `WEFT_SECRET_KEY_BEFORE` may be removed.
    pub may_end: bool,
}

/// How many values of one kind are under the key a change moves away from, and under no key held.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct SealedValues {
    /// `variables`, `ssh_keys`, `cloud_tokens`, `bucket_secrets`, `service_passwords`, `backup_secrets` or `answers`.
    pub kind: String,
    pub leaving: usize,
    /// Under no key this control plane holds: started with `WEFT_SECRET_KEY_LOST=1`, they stay as they are, unread.
    pub unopenable: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct ServerOnKeyBefore {
    pub server: String,
    pub team: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct DeploymentOnKeyBefore {
    pub team: String,
    pub project: String,
    pub revision: String,
}

/// "1 variable and 2 SSH keys", each kind by its name in `SealedValues::kind`, those with none left out; "no values"
/// when every count is none.
pub fn counted(counts: &[(&str, usize)]) -> String {
    let named: Vec<String> = counts
        .iter()
        .filter(|(_, count)| *count > 0)
        .map(|(kind, count)| format!("{count} {}", noun(kind, *count)))
        .collect();
    match named.as_slice() {
        [] => "no values".to_owned(),
        [one] => one.clone(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
    }
}

fn noun(kind: &str, count: usize) -> String {
    let (one, many) = match kind {
        "variables" => ("variable", "variables"),
        "ssh_keys" => ("SSH key", "SSH keys"),
        "cloud_tokens" => ("cloud token", "cloud tokens"),
        "bucket_secrets" => ("bucket secret", "bucket secrets"),
        "service_passwords" => ("service password", "service passwords"),
        "backup_secrets" => ("backup secret", "backup secrets"),
        "answers" => ("kept answer", "kept answers"),
        other => return other.replace('_', " "),
    };
    (if count == 1 { one } else { many }).to_owned()
}

#[cfg(test)]
mod tests {
    use super::counted;

    #[test]
    fn says_each_kind_with_any_by_its_count_and_none_as_no_values() {
        assert_eq!(counted(&[("variables", 1), ("ssh_keys", 0)]), "1 variable");
        assert_eq!(
            counted(&[("variables", 2), ("ssh_keys", 1), ("answers", 3)]),
            "2 variables, 1 SSH key and 3 kept answers"
        );
        assert_eq!(counted(&[("cloud_tokens", 0)]), "no values");
        assert_eq!(
            counted(&[("bucket_secrets", 1), ("cloud_tokens", 2)]),
            "1 bucket secret and 2 cloud tokens"
        );
    }
}
