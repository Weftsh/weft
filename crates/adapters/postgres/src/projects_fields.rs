//! How a project's freeze, memory, build settings and access grantees are kept in the projects table.

use sqlx::PgConnection;
use weft_domain::{AccessPolicy, FreezeAfter, Grantee, MemoryFigure, ProjectBuild, ProjectId, RootDirectory};
use weft_ports::Settings;

/// When an environment freezes, as kept: a week of minutes fits an `integer` many times over.
pub(crate) fn stored(after: FreezeAfter) -> Option<i32> {
    after.stored().map(|minutes| i32::try_from(minutes).unwrap_or(i32::MAX))
}

/// The memory an environment gets, as kept: 65,536 megabytes fit an `integer` many times over.
pub(crate) fn megabytes(figure: MemoryFigure) -> Option<i32> {
    figure.stored().map(|megabytes| i32::try_from(megabytes).unwrap_or(i32::MAX))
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

/// Keeps what of `now` is not as it was, `had`, in the row of `project`, which `tx` holds. The rest is not written: what
/// this release read of it may be less than what a newer one kept there.
pub(crate) async fn keep(
    tx: &mut PgConnection,
    project: &ProjectId,
    had: &Settings,
    now: &Settings,
) -> sqlx::Result<()> {
    if now.access != had.access {
        let access = &now.access;
        sqlx::query(
            "UPDATE projects SET access_grantees = $2, protect_production = $3, private = $4 WHERE id = $1",
        )
        .bind(project.as_str())
        .bind(grantees(access))
        .bind(access.protect_production)
        .bind(access.private)
        .execute(&mut *tx)
        .await?;
    }
    if now.freeze != had.freeze {
        sqlx::query(
            "UPDATE projects SET freeze_previews_minutes = $2, freeze_production_minutes = $3 WHERE id = $1",
        )
        .bind(project.as_str())
        .bind(stored(now.freeze.previews))
        .bind(stored(now.freeze.production))
        .execute(&mut *tx)
        .await?;
    }
    if now.memory != had.memory {
        sqlx::query("UPDATE projects SET memory_production_mb = $2, memory_previews_mb = $3 WHERE id = $1")
            .bind(project.as_str())
            .bind(megabytes(now.memory.production))
            .bind(megabytes(now.memory.previews))
            .execute(&mut *tx)
            .await?;
    }
    if now.build != had.build {
        sqlx::query("UPDATE projects SET build_settings = $2 WHERE id = $1")
            .bind(project.as_str())
            .bind(build_settings(&now.build))
            .execute(&mut *tx)
            .await?;
    }
    Ok(())
}
