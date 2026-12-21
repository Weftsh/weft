//! How a project's freeze, build settings and access grantees are kept in the projects table.

use weft_domain::{AccessPolicy, FreezeAfter, ProjectBuild};

/// When an environment freezes, as kept: a week of minutes fits an `integer` many times over.
pub(crate) fn stored(after: FreezeAfter) -> Option<i32> {
    after.stored().map(|minutes| i32::try_from(minutes).unwrap_or(i32::MAX))
}

/// A project's own build settings, as kept: JSON with a key for each one set, or null for none.
pub(crate) fn build_settings(build: &ProjectBuild) -> Option<String> {
    (!build.is_empty()).then(|| serde_json::to_string(build).unwrap_or_default())
}

/// Who `access` lets in, as kept.
pub(crate) fn grantees(access: &AccessPolicy) -> String {
    access.grantees().iter().map(ToString::to_string).collect::<Vec<_>>().join(" ")
}
