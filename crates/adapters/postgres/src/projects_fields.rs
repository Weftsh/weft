//! How a project's freeze, build settings and access grantees are kept in the projects table.

use sqlx::PgConnection;
use weft_domain::{AccessPolicy, FreezeAfter, Grantee, ProjectBuild, ProjectId, RootDirectory};
use weft_ports::Settings;

/// When an environment freezes, as kept: a week of minutes fits an `integer` many times over.
pub(crate) fn stored(after: FreezeAfter) -> Option<i32> {
    after.stored().map(|minutes| i32::try_from(minutes).unwrap_or(i32::MAX))
}

/// A project's own build settings, as kept: JSON with a key for each one set, or null for none.
pub(crate) fn build_settings(build: &ProjectBuild) -> Option<String> {
    (!build.is_empty()).then(|| serde_json::to_string(build).unwrap_or_default())
}

/// A project's own build settings from what is kept of them: settings that fail each deploy, naming themselves, where this
/// release cannot read them.
pub(crate) fn build(kept: Option<&str>) -> ProjectBuild {
    let Some(kept) = kept else { return ProjectBuild::default() };
    serde_json::from_str(kept).unwrap_or_else(|_| ProjectBuild::unreadable())
}

/// The root directory of a project or of a build of it, from what is kept: one no repository has, where this release
/// cannot read it.
pub(crate) fn root(kept: Option<&str>) -> Option<RootDirectory> {
    let kept = kept?;
    RootDirectory::parse(kept).unwrap_or_else(|_| Some(RootDirectory::unreadable(kept)))
}

/// A policy as kept: who it lets in, as people name them, space-separated; `None` for the default. Someone named in
/// words this release cannot read is let in by nothing, and still named.
pub(crate) fn access(grantees: Option<&str>, protect_production: bool, private: bool) -> AccessPolicy {
    let Some(grantees) = grantees else {
        return AccessPolicy { protect_production, private, ..AccessPolicy::default() };
    };
    let grantees: Vec<Grantee> = grantees
        .split_whitespace()
        .map(|who| Grantee::parse(who).unwrap_or_else(|_| Grantee::Unread(who.to_owned())))
        .collect();
    AccessPolicy { private, ..AccessPolicy::from_grantees(&grantees, protect_production) }
}

/// Who `access` lets in, as kept.
pub(crate) fn grantees(access: &AccessPolicy) -> String {
    access.grantees().iter().map(ToString::to_string).collect::<Vec<_>>().join(" ")
}

/// Keeps a project's settings in place of those it had, whose row `tx` holds.
pub(crate) async fn keep(
    tx: &mut PgConnection,
    project: &ProjectId,
    settings: &Settings,
) -> sqlx::Result<()> {
    let Settings { access, freeze, build } = settings;
    let kept = sqlx::query(
        "UPDATE projects SET access_grantees = $2, protect_production = $3, private = $4, freeze_previews_minutes = $5, \
         freeze_production_minutes = $6, build_settings = $7 WHERE id = $1",
    );
    let kept = kept.bind(project.as_str()).bind(grantees(access)).bind(access.protect_production);
    let kept = kept.bind(access.private).bind(stored(freeze.previews)).bind(stored(freeze.production));
    kept.bind(build_settings(build)).execute(tx).await.map(|_| ())
}
