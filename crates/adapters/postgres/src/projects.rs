use sqlx::postgres::PgRow;
use weft_domain::{
    DeployPaths, FirewallChange, FreezeAfter, FreezePolicy, MemoryFigure, MemoryFigures, Project, ProjectId,
    ProjectSlug, RepoRef, RevisionId, RootDirectory, ServerId, TeamId,
};
use weft_ports::{FirewallChanged, ProjectStore, ProjectStoreError, Settings};

use crate::projects_fields::{ENDED_ON, START, STARTED_BY, access, build, changed, root, stopped, stops};
use crate::rows::Columns;
use crate::{PgStores, corrupt, is_unique_violation, millis, readable, timestamp};

/// The columns a project is read from, as a macro so every query stays a literal `concat!` builds.
macro_rules! project_columns {
    () => {
        "id, team, name, repo, created_at, root_directory, access_grantees, protect_production, \
         freeze_previews_minutes, freeze_production_minutes, firewall_rules, rate_limit_requests, \
         rate_limit_seconds, production_branch, branch_previews_enabled, auto_deploy, worker_only, \
         uptime_alerts_enabled, uptime_recovery_alerts, downtime_alert_delay_seconds, \
         pause_alerts_during_deploy, build_settings, private, imported_from, \
         memory_production_mb, memory_previews_mb, stops, stopped_at, stopped_by, stop_starts_with, stop_waits, \
         deploy_paths"
    };
}
pub(crate) use project_columns;

/// A project from its row, read by column name: there are more columns than sqlx reads into a tuple. What of it this
/// release cannot read is read closed (`projects_fields`): the project is there to see, set right and delete, and
/// nothing of it is served, let in or built that should not be. Only a row whose names do not read is no project.
pub(crate) fn project<R: Columns>(row: &R) -> Result<Project, ProjectStoreError> {
    let bad = |e: &dyn std::fmt::Display| ProjectStoreError::Unavailable(corrupt("projects", e));
    let text = |name: &str| row.column::<String>(name).map_err(|e| bad(&e));
    let maybe = |name: &str| row.column::<Option<String>>(name).map_err(|e| bad(&e));
    let flag = |name: &str| row.column::<bool>(name).map_err(|e| bad(&e));
    let number = |name: &str| row.column::<Option<i32>>(name).map_err(|e| bad(&e));
    let after = |name: &str| -> Result<FreezeAfter, ProjectStoreError> {
        Ok(FreezeAfter::from_stored(number(name)?.and_then(|minutes| u32::try_from(minutes).ok())))
    };
    let memory = |name: &str| -> Result<MemoryFigure, ProjectStoreError> {
        Ok(MemoryFigure::from_stored(number(name)?.and_then(|megabytes| u32::try_from(megabytes).ok())))
    };
    Ok(Project {
        id: ProjectId::parse(&text("id")?).map_err(|e| bad(&e))?,
        team: TeamId::parse(&text("team")?).map_err(|e| bad(&e))?,
        name: ProjectSlug::parse(&text("name")?).map_err(|e| bad(&e))?,
        repo: RepoRef::parse(&text("repo")?).map_err(|e| bad(&e))?,
        root: root(maybe("root_directory")?.as_deref()),
        access: access(maybe("access_grantees")?.as_deref(), flag("protect_production")?, flag("private")?),
        freeze: FreezePolicy {
            previews: after("freeze_previews_minutes")?,
            production: after("freeze_production_minutes")?,
        },
        memory: MemoryFigures {
            previews: memory("memory_previews_mb")?,
            production: memory("memory_production_mb")?,
        },
        firewall: crate::firewall::read(
            &text("firewall_rules")?,
            number("rate_limit_requests")?,
            number("rate_limit_seconds")?,
        ),
        production_branch: text("production_branch")?,
        branch_previews_enabled: flag("branch_previews_enabled")?,
        auto_deploy: flag("auto_deploy")?,
        deploy_paths: crate::project_deploy_paths::kept(row),
        worker_only: flag("worker_only")?,
        uptime_alerts_enabled: flag("uptime_alerts_enabled")?,
        uptime_recovery_alerts: flag("uptime_recovery_alerts")?,
        downtime_alert_delay_seconds: number("downtime_alert_delay_seconds")?
            .and_then(|seconds| u32::try_from(seconds).ok()),
        pause_alerts_during_deploy: row
            .column::<Option<bool>>("pause_alerts_during_deploy")
            .map_err(|e| bad(&e))?,
        build: build(maybe("build_settings")?.as_deref()),
        imported_from: maybe("imported_from")?,
        stopped: stopped(row),
        stops: stops(row),
        created_at: timestamp(row.column::<i64>("created_at").map_err(|e| bad(&e))?),
    })
}

pub(crate) fn unavailable(error: impl std::fmt::Display) -> ProjectStoreError {
    ProjectStoreError::Unavailable(error.to_string())
}

/// A project by its id.
pub(crate) const BY_ID: &str = concat!("SELECT ", project_columns!(), " FROM projects WHERE id = $1");

/// A team's projects.
pub(crate) const OF_TEAM: &str =
    concat!("SELECT ", project_columns!(), " FROM projects WHERE team = $1 ORDER BY name");

impl ProjectStore for PgStores {
    async fn create(&self, project: Project) -> Result<(), ProjectStoreError> {
        let mut tx = self.pool.begin().await.map_err(unavailable)?;
        let stop = project.stopped.as_ref();
        let inserted = sqlx::query(
            "INSERT INTO projects (id, team, name, repo, created_at, root_directory, access_grantees, \
             protect_production, freeze_previews_minutes, freeze_production_minutes, firewall_rules, \
             rate_limit_requests, rate_limit_seconds, production_branch, branch_previews_enabled, \
             auto_deploy, worker_only, uptime_alerts_enabled, uptime_recovery_alerts, \
             downtime_alert_delay_seconds, pause_alerts_during_deploy, build_settings, private, \
             imported_from, memory_production_mb, memory_previews_mb, stops, stopped_at, stopped_by, \
             stop_starts_with, stop_waits, deploy_paths) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15, $16, $17, $18, \
             $19, $20, $21, $22, $23, $24, $25, $26, $27, $28, $29, $30, $31, $32)",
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
        .bind(crate::projects_fields::megabytes(project.memory.production))
        .bind(crate::projects_fields::megabytes(project.memory.previews))
        .bind(i64::try_from(project.stops).unwrap_or(i64::MAX))
        .bind(stop.map(|stop| millis(stop.at)))
        .bind(stop.map(|stop| stop.by.as_str()))
        .bind(stop.and_then(|stop| stop.starts_with.as_ref()).map(RevisionId::as_str))
        .bind(stop.map_or_else(Vec::new, |stop| stop.waits.iter().map(ServerId::as_str).collect()))
        .bind(project.deploy_paths.paths())
        .execute(&mut *tx)
        .await;
        match inserted {
            Ok(_) => {}
            Err(error) if is_unique_violation(&error) => {
                return Err(ProjectStoreError::NameTaken(project.name));
            }
            Err(error) => return Err(unavailable(error)),
        }
        Self::start_past_old_keys(&mut tx, &project).await.map_err(unavailable)?;
        tx.commit().await.map_err(unavailable)
    }

    async fn find(&self, team: &TeamId, name: &ProjectSlug) -> Result<Option<Project>, ProjectStoreError> {
        let row: Option<PgRow> = sqlx::query(concat!(
            "SELECT ",
            project_columns!(),
            " FROM projects WHERE team = $1 AND name = $2"
        ))
        .bind(team.as_str())
        .bind(name.as_str())
        .fetch_optional(&self.pool)
        .await
        .map_err(unavailable)?;
        row.as_ref().map(project).transpose()
    }

    async fn by_scope(&self, scope: &str) -> Result<Option<Project>, ProjectStoreError> {
        let found = crate::project_scopes::with_scope(&self.pool, scope).await.map_err(unavailable)?;
        let Some(id) = found else { return Ok(None) };
        self.by_id(&id).await
    }

    async fn by_id(&self, id: &ProjectId) -> Result<Option<Project>, ProjectStoreError> {
        let row: Option<PgRow> =
            sqlx::query(BY_ID).bind(id.as_str()).fetch_optional(&self.pool).await.map_err(unavailable)?;
        row.as_ref().map(project).transpose()
    }

    async fn with_repo(&self, repo: &RepoRef) -> Result<Vec<Project>, ProjectStoreError> {
        let rows: Vec<PgRow> = sqlx::query(concat!(
            "SELECT ",
            project_columns!(),
            " FROM projects WHERE repo = $1 ORDER BY name COLLATE \"C\""
        ))
        .bind(repo.to_string())
        .fetch_all(&self.pool)
        .await
        .map_err(unavailable)?;
        Ok(readable(&rows, project))
    }

    async fn all(&self) -> Result<Vec<Project>, ProjectStoreError> {
        let rows: Vec<PgRow> =
            sqlx::query(concat!("SELECT ", project_columns!(), " FROM projects ORDER BY name"))
                .fetch_all(&self.pool)
                .await
                .map_err(unavailable)?;
        Ok(readable(&rows, project))
    }

    async fn list(&self, team: &TeamId) -> Result<Vec<Project>, ProjectStoreError> {
        let rows: Vec<PgRow> =
            sqlx::query(OF_TEAM).bind(team.as_str()).fetch_all(&self.pool).await.map_err(unavailable)?;
        Ok(readable(&rows, project))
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

    async fn set_deploy_paths(&self, id: &ProjectId, paths: &DeployPaths) -> Result<bool, ProjectStoreError> {
        crate::project_deploy_paths::set(self, id, paths).await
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

    async fn change_settings(
        &self,
        id: &ProjectId,
        change: &mut (dyn FnMut(&mut Settings) -> bool + Send),
    ) -> Result<Option<Project>, ProjectStoreError> {
        let mut tx = self.pool.begin().await.map_err(unavailable)?;
        let row: Option<PgRow> =
            sqlx::query(concat!("SELECT ", project_columns!(), " FROM projects WHERE id = $1 FOR UPDATE"))
                .bind(id.as_str())
                .fetch_optional(&mut *tx)
                .await
                .map_err(unavailable)?;
        let Some(mut found) = row.as_ref().map(project).transpose()? else { return Ok(None) };
        let (had, mut settings) = (Settings::of(&found), Settings::of(&found));
        if change(&mut settings) {
            crate::projects_fields::keep(&mut tx, id, &had, &settings).await.map_err(unavailable)?;
            settings.set(&mut found);
        }
        tx.commit().await.map_err(unavailable)?;
        Ok(Some(found))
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

    async fn start(&self, project: &ProjectId) -> Result<bool, ProjectStoreError> {
        changed(sqlx::query(START).bind(project.as_str()), self).await
    }

    async fn starts_with(
        &self,
        project: &ProjectId,
        revision: &RevisionId,
        number: u64,
        over: Option<&RevisionId>,
    ) -> Result<bool, ProjectStoreError> {
        crate::projects_fields::starts_with(self, project, revision, number, over).await
    }

    async fn started_by(
        &self,
        project: &ProjectId,
        revision: &RevisionId,
    ) -> Result<bool, ProjectStoreError> {
        changed(sqlx::query(STARTED_BY).bind(project.as_str()).bind(revision.as_str()), self).await
    }

    async fn ended_on(
        &self,
        project: &ProjectId,
        server: &ServerId,
        number: u64,
    ) -> Result<bool, ProjectStoreError> {
        // A number no stop can have is of none.
        let Ok(number) = i64::try_from(number) else { return Ok(false) };
        changed(sqlx::query(ENDED_ON).bind(project.as_str()).bind(server.as_str()).bind(number), self).await
    }
}
