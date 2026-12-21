use sqlx::Row as _;
use sqlx::postgres::PgRow;
use weft_domain::FirewallChange;
use weft_domain::{
    AccessPolicy, FreezeAfter, FreezePolicy, Grantee, Project, ProjectBuild, ProjectId, ProjectSlug, RepoRef,
    RootDirectory, TeamId,
};
use weft_ports::{FirewallChanged, ProjectStore, ProjectStoreError};

use crate::{PgStores, corrupt, is_unique_violation, millis, timestamp};

/// The columns a project is read from, as a macro so every query stays a literal `concat!` builds.
macro_rules! columns {
    () => {
        "id, team, name, repo, created_at, root_directory, access_grantees, protect_production, \
         freeze_previews_minutes, freeze_production_minutes, firewall_rules, rate_limit_requests, \
         rate_limit_seconds, production_branch, branch_previews_enabled, auto_deploy, worker_only, \
         uptime_alerts_enabled, uptime_recovery_alerts, downtime_alert_delay_seconds, \
         pause_alerts_during_deploy, build_settings, private, imported_from"
    };
}

/// A policy as kept: who it lets in, as people name them, space-separated; `None` for the default.
fn access(grantees: Option<&str>, protect_production: bool, private: bool) -> Result<AccessPolicy, String> {
    let Some(grantees) = grantees else {
        return Ok(AccessPolicy { protect_production, private, ..AccessPolicy::default() });
    };
    let grantees: Vec<Grantee> = grantees
        .split_whitespace()
        .map(Grantee::parse)
        .collect::<Result<_, _>>()
        .map_err(|e| e.to_string())?;
    Ok(AccessPolicy { private, ..AccessPolicy::from_grantees(&grantees, protect_production) })
}

/// A project from its row, read by column name: there are more columns than sqlx reads into a tuple.
fn project(row: &PgRow) -> Result<Project, ProjectStoreError> {
    let bad = |e: &dyn std::fmt::Display| ProjectStoreError::Unavailable(corrupt("projects", e));
    let text = |column: &str| row.try_get::<String, _>(column).map_err(|e| bad(&e));
    let maybe = |column: &str| row.try_get::<Option<String>, _>(column).map_err(|e| bad(&e));
    let flag = |column: &str| row.try_get::<bool, _>(column).map_err(|e| bad(&e));
    let number = |column: &str| row.try_get::<Option<i32>, _>(column).map_err(|e| bad(&e));
    let after = |column: &str| -> Result<FreezeAfter, ProjectStoreError> {
        let minutes = number(column)?.map(u32::try_from).transpose().map_err(|e| bad(&e))?;
        Ok(FreezeAfter::from_stored(minutes))
    };
    let access = access(maybe("access_grantees")?.as_deref(), flag("protect_production")?, flag("private")?);
    let firewall = crate::firewall::read(
        &text("firewall_rules")?,
        number("rate_limit_requests")?,
        number("rate_limit_seconds")?,
    );
    Ok(Project {
        id: ProjectId::parse(&text("id")?).map_err(|e| bad(&e))?,
        team: TeamId::parse(&text("team")?).map_err(|e| bad(&e))?,
        name: ProjectSlug::parse(&text("name")?).map_err(|e| bad(&e))?,
        repo: RepoRef::parse(&text("repo")?).map_err(|e| bad(&e))?,
        root: RootDirectory::parse(&maybe("root_directory")?.unwrap_or_default()).map_err(|e| bad(&e))?,
        access: access.map_err(|e| bad(&e))?,
        freeze: FreezePolicy {
            previews: after("freeze_previews_minutes")?,
            production: after("freeze_production_minutes")?,
        },
        firewall: firewall.map_err(|e| bad(&e))?,
        production_branch: text("production_branch")?,
        branch_previews_enabled: flag("branch_previews_enabled")?,
        auto_deploy: flag("auto_deploy")?,
        worker_only: flag("worker_only")?,
        uptime_alerts_enabled: flag("uptime_alerts_enabled")?,
        uptime_recovery_alerts: flag("uptime_recovery_alerts")?,
        downtime_alert_delay_seconds: number("downtime_alert_delay_seconds")?
            .map(u32::try_from)
            .transpose()
            .map_err(|e| bad(&e))?,
        pause_alerts_during_deploy: row
            .try_get::<Option<bool>, _>("pause_alerts_during_deploy")
            .map_err(|e| bad(&e))?,
        build: maybe("build_settings")?
            .as_deref()
            .map(serde_json::from_str)
            .transpose()
            .map_err(|e| bad(&e))?
            .unwrap_or_default(),
        imported_from: maybe("imported_from")?,
        created_at: timestamp(row.try_get::<i64, _>("created_at").map_err(|e| bad(&e))?),
    })
}

fn unavailable(error: impl std::fmt::Display) -> ProjectStoreError {
    ProjectStoreError::Unavailable(error.to_string())
}

impl ProjectStore for PgStores {
    async fn create(&self, project: Project) -> Result<(), ProjectStoreError> {
        let inserted = sqlx::query(
            "INSERT INTO projects (id, team, name, repo, created_at, root_directory, access_grantees, \
             protect_production, freeze_previews_minutes, freeze_production_minutes, firewall_rules, \
             rate_limit_requests, rate_limit_seconds, production_branch, branch_previews_enabled, \
             auto_deploy, worker_only, uptime_alerts_enabled, uptime_recovery_alerts, \
             downtime_alert_delay_seconds, pause_alerts_during_deploy, build_settings, private, \
             imported_from) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15, $16, $17, $18, \
             $19, $20, $21, $22, $23, $24)",
        )
        .bind(project.id.as_str())
        .bind(project.team.as_str())
        .bind(project.name.as_str())
        .bind(project.repo.to_string())
        .bind(millis(project.created_at))
        .bind(project.root.as_ref().map(RootDirectory::as_str))
        .bind(crate::projects_fields::grantees(&project.access))
        .bind(project.access.protect_production)
        .bind(crate::projects_fields::stored(project.freeze.previews))
        .bind(crate::projects_fields::stored(project.freeze.production))
        .bind(crate::firewall::rules(&project.firewall))
        .bind(crate::firewall::limit(&project.firewall).0)
        .bind(crate::firewall::limit(&project.firewall).1)
        .bind(&project.production_branch)
        .bind(project.branch_previews_enabled)
        .bind(project.auto_deploy)
        .bind(project.worker_only)
        .bind(project.uptime_alerts_enabled)
        .bind(project.uptime_recovery_alerts)
        .bind(project.downtime_alert_delay_seconds.map(|s| i32::try_from(s).unwrap_or(i32::MAX)))
        .bind(project.pause_alerts_during_deploy)
        .bind(crate::projects_fields::build_settings(&project.build))
        .bind(project.access.private)
        .bind(project.imported_from.as_deref())
        .execute(&self.pool)
        .await;
        match inserted {
            Ok(_) => Ok(()),
            Err(error) if is_unique_violation(&error) => Err(ProjectStoreError::NameTaken(project.name)),
            Err(error) => Err(unavailable(error)),
        }
    }

    async fn find(&self, team: &TeamId, name: &ProjectSlug) -> Result<Option<Project>, ProjectStoreError> {
        let row: Option<PgRow> =
            sqlx::query(concat!("SELECT ", columns!(), " FROM projects WHERE team = $1 AND name = $2"))
                .bind(team.as_str())
                .bind(name.as_str())
                .fetch_optional(&self.pool)
                .await
                .map_err(unavailable)?;
        row.as_ref().map(project).transpose()
    }

    async fn named(&self, name: &ProjectSlug) -> Result<Option<Project>, ProjectStoreError> {
        let row: Option<PgRow> =
            sqlx::query(concat!("SELECT ", columns!(), " FROM projects WHERE name = $1"))
                .bind(name.as_str())
                .fetch_optional(&self.pool)
                .await
                .map_err(unavailable)?;
        row.as_ref().map(project).transpose()
    }

    async fn by_scope(&self, scope: &str) -> Result<Option<Project>, ProjectStoreError> {
        // Scope is derived from the id (decision 0195); list and match until a column holds it.
        let rows: Vec<PgRow> = sqlx::query(concat!("SELECT ", columns!(), " FROM projects"))
            .fetch_all(&self.pool)
            .await
            .map_err(unavailable)?;
        for row in &rows {
            let found = project(row)?;
            if weft_domain::project_scope(&found.id) == scope {
                return Ok(Some(found));
            }
        }
        Ok(None)
    }

    async fn by_id(&self, id: &ProjectId) -> Result<Option<Project>, ProjectStoreError> {
        let row: Option<PgRow> = sqlx::query(concat!("SELECT ", columns!(), " FROM projects WHERE id = $1"))
            .bind(id.as_str())
            .fetch_optional(&self.pool)
            .await
            .map_err(unavailable)?;
        row.as_ref().map(project).transpose()
    }

    async fn with_repo(&self, repo: &RepoRef) -> Result<Vec<Project>, ProjectStoreError> {
        let rows: Vec<PgRow> = sqlx::query(concat!(
            "SELECT ",
            columns!(),
            " FROM projects WHERE repo = $1 ORDER BY name COLLATE \"C\""
        ))
        .bind(repo.to_string())
        .fetch_all(&self.pool)
        .await
        .map_err(unavailable)?;
        rows.iter().map(project).collect()
    }

    async fn all(&self) -> Result<Vec<Project>, ProjectStoreError> {
        let rows: Vec<PgRow> = sqlx::query(concat!("SELECT ", columns!(), " FROM projects ORDER BY name"))
            .fetch_all(&self.pool)
            .await
            .map_err(unavailable)?;
        rows.iter().map(project).collect()
    }

    async fn list(&self, team: &TeamId) -> Result<Vec<Project>, ProjectStoreError> {
        let rows: Vec<PgRow> =
            sqlx::query(concat!("SELECT ", columns!(), " FROM projects WHERE team = $1 ORDER BY name"))
                .bind(team.as_str())
                .fetch_all(&self.pool)
                .await
                .map_err(unavailable)?;
        rows.iter().map(project).collect()
    }

    async fn set_root(
        &self,
        project: &ProjectId,
        root: Option<&RootDirectory>,
    ) -> Result<bool, ProjectStoreError> {
        let updated = sqlx::query("UPDATE projects SET root_directory = $2 WHERE id = $1")
            .bind(project.as_str())
            .bind(root.map(RootDirectory::as_str))
            .execute(&self.pool)
            .await
            .map_err(unavailable)?;
        Ok(updated.rows_affected() > 0)
    }

    async fn set_production_branch(
        &self,
        project: &ProjectId,
        branch: &str,
    ) -> Result<bool, ProjectStoreError> {
        let updated = sqlx::query("UPDATE projects SET production_branch = $2 WHERE id = $1")
            .bind(project.as_str())
            .bind(branch)
            .execute(&self.pool)
            .await
            .map_err(unavailable)?;
        Ok(updated.rows_affected() > 0)
    }

    async fn set_branch_previews_enabled(
        &self,
        project: &ProjectId,
        enabled: bool,
    ) -> Result<bool, ProjectStoreError> {
        let updated = sqlx::query("UPDATE projects SET branch_previews_enabled = $2 WHERE id = $1")
            .bind(project.as_str())
            .bind(enabled)
            .execute(&self.pool)
            .await
            .map_err(unavailable)?;
        Ok(updated.rows_affected() > 0)
    }

    async fn set_auto_deploy(&self, project: &ProjectId, enabled: bool) -> Result<bool, ProjectStoreError> {
        let updated = sqlx::query("UPDATE projects SET auto_deploy = $2 WHERE id = $1")
            .bind(project.as_str())
            .bind(enabled)
            .execute(&self.pool)
            .await
            .map_err(unavailable)?;
        Ok(updated.rows_affected() > 0)
    }

    async fn set_worker_only(&self, project: &ProjectId, enabled: bool) -> Result<bool, ProjectStoreError> {
        let updated = sqlx::query("UPDATE projects SET worker_only = $2 WHERE id = $1")
            .bind(project.as_str())
            .bind(enabled)
            .execute(&self.pool)
            .await
            .map_err(unavailable)?;
        Ok(updated.rows_affected() > 0)
    }

    async fn set_uptime_alerts_enabled(
        &self,
        project: &ProjectId,
        enabled: bool,
    ) -> Result<bool, ProjectStoreError> {
        let updated = sqlx::query("UPDATE projects SET uptime_alerts_enabled = $2 WHERE id = $1")
            .bind(project.as_str())
            .bind(enabled)
            .execute(&self.pool)
            .await
            .map_err(unavailable)?;
        Ok(updated.rows_affected() > 0)
    }

    async fn set_uptime_recovery_alerts(
        &self,
        project: &ProjectId,
        enabled: bool,
    ) -> Result<bool, ProjectStoreError> {
        let updated = sqlx::query("UPDATE projects SET uptime_recovery_alerts = $2 WHERE id = $1")
            .bind(project.as_str())
            .bind(enabled)
            .execute(&self.pool)
            .await
            .map_err(unavailable)?;
        Ok(updated.rows_affected() > 0)
    }

    async fn set_downtime_alert_delay_seconds(
        &self,
        project: &ProjectId,
        seconds: Option<u32>,
    ) -> Result<bool, ProjectStoreError> {
        let updated = sqlx::query("UPDATE projects SET downtime_alert_delay_seconds = $2 WHERE id = $1")
            .bind(project.as_str())
            .bind(seconds.map(|s| i32::try_from(s).unwrap_or(i32::MAX)))
            .execute(&self.pool)
            .await
            .map_err(unavailable)?;
        Ok(updated.rows_affected() > 0)
    }

    async fn set_pause_alerts_during_deploy(
        &self,
        project: &ProjectId,
        pause: Option<bool>,
    ) -> Result<bool, ProjectStoreError> {
        let updated = sqlx::query("UPDATE projects SET pause_alerts_during_deploy = $2 WHERE id = $1")
            .bind(project.as_str())
            .bind(pause)
            .execute(&self.pool)
            .await
            .map_err(unavailable)?;
        Ok(updated.rows_affected() > 0)
    }

    async fn set_access(
        &self,
        project: &ProjectId,
        access: &AccessPolicy,
    ) -> Result<bool, ProjectStoreError> {
        let updated = sqlx::query(
            "UPDATE projects SET access_grantees = $2, protect_production = $3, private = $4 WHERE id = $1",
        )
        .bind(project.as_str())
        .bind(crate::projects_fields::grantees(access))
        .bind(access.protect_production)
        .bind(access.private)
        .execute(&self.pool)
        .await
        .map_err(unavailable)?;
        Ok(updated.rows_affected() > 0)
    }

    async fn set_freeze(&self, project: &ProjectId, freeze: FreezePolicy) -> Result<bool, ProjectStoreError> {
        let updated = sqlx::query(
            "UPDATE projects SET freeze_previews_minutes = $2, freeze_production_minutes = $3 WHERE id = $1",
        )
        .bind(project.as_str())
        .bind(crate::projects_fields::stored(freeze.previews))
        .bind(crate::projects_fields::stored(freeze.production))
        .execute(&self.pool)
        .await
        .map_err(unavailable)?;
        Ok(updated.rows_affected() > 0)
    }

    async fn set_build(&self, project: &ProjectId, build: &ProjectBuild) -> Result<bool, ProjectStoreError> {
        let updated = sqlx::query("UPDATE projects SET build_settings = $2 WHERE id = $1")
            .bind(project.as_str())
            .bind(crate::projects_fields::build_settings(build))
            .execute(&self.pool)
            .await
            .map_err(unavailable)?;
        Ok(updated.rows_affected() > 0)
    }

    async fn set_imported_from(&self, project: &ProjectId, vercel: &str) -> Result<bool, ProjectStoreError> {
        let updated = sqlx::query("UPDATE projects SET imported_from = $2 WHERE id = $1")
            .bind(project.as_str())
            .bind(vercel)
            .execute(&self.pool)
            .await
            .map_err(unavailable)?;
        Ok(updated.rows_affected() > 0)
    }

    async fn change_firewall(
        &self,
        project: &ProjectId,
        change: FirewallChange,
    ) -> Result<FirewallChanged, ProjectStoreError> {
        crate::firewall::change(self, project, change).await
    }
}
