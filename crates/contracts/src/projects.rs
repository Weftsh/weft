//! Projects on the wire.

use serde::{Deserialize, Serialize};
use weft_domain::{EnvTarget, Project, production_host};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(deny_unknown_fields)]
pub struct CreateProject {
    pub name: String,
    /// `owner/name` on GitHub.
    pub repo: String,
    /// Where in the repository the project lives, such as `web/site`; the root when absent or empty.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub root_directory: Option<String>,
    /// The branch whose deploys go to production (decision 0065) [default: `main`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub production_branch: Option<String>,
    /// Custom relative Dockerfile path (such as `ci_cd/Dockerfile`), or `none` to skip root `Dockerfile` detection.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dockerfile_path: Option<String>,
    /// Node version for builds (`20`, `22.x`, `22.14.0`, `lts/*`); wins over repo pins. Omit for auto-detect.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub node_version: Option<String>,
}

/// A change to a project's settings: each field given is changed, the root directory and production branch from
/// the next deploy.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(deny_unknown_fields)]
pub struct UpdateProject {
    /// Where in the repository the project lives; empty for the repository's root.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub root_directory: Option<String>,
    /// The branch whose deploys go to production from now on; a build under way stays what it was made as.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub production_branch: Option<String>,
    /// When its previews freeze once idle: minutes (1 to 10080), `never`, or `default` (decision 0051).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub freeze_previews: Option<String>,
    /// When production freezes once idle: minutes (1 to 10080), `never`, or `default` (never).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub freeze_production: Option<String>,
    /// How much memory each running instance of production gets from its next deploy: whole megabytes (128 to 65536), or
    /// `default` (512) (decision 0257).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub memory_production: Option<String>,
    /// The same of its previews, whose `default` is 256.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub memory_previews: Option<String>,
    /// The project's own install command (decision 0098); empty clears it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub install_command: Option<String>,
    /// The project's own build command; empty clears it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub build_command: Option<String>,
    /// The project's own output directory, inside the project's; empty clears it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output_directory: Option<String>,
    /// The project's own development command, for `weft dev`; empty clears it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dev_command: Option<String>,
    /// Custom relative Dockerfile path (such as `ci_cd/Dockerfile`), or `none` to skip root `Dockerfile`
    /// auto-detection; empty clears it back to auto-detection.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dockerfile_path: Option<String>,
    /// Node version for builds (`20`, `22.x`, `22.14.0`, `lts/*`); wins over repo pins. Empty or `auto` clears
    /// it back to auto-detect (repo pin, else Node 22 LTS).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub node_version: Option<String>,
    /// Whether pushes and pull requests to non-production branches create preview deployments: `on` or `off`
    /// (default `on`). Production branch pushes always deploy.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub branch_previews_enabled: Option<String>,
    /// Whether GitHub pushes create deployments: `on` or `off` (default `on`, decision 0203). Manual deploys
    /// still build when off.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub auto_deploy: Option<String>,
    /// Whether a Dockerfile deploy's one process is a worker with no HTTP PORT: `on` or `off` (default `off`,
    /// decision 0206). Applies from the next deploy.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub worker_only: Option<String>,
    /// Whether production down/up is mailed: `on` or `off` (default `on`, decision 0197).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub uptime_alerts_enabled: Option<String>,
    /// Whether recovery (`back up`) mails are sent: `on` or `off` (default `on`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub uptime_recovery_alerts: Option<String>,
    /// Continuous downtime before a production-down mail, in seconds; `default` clears the override.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub downtime_alert_delay_seconds: Option<String>,
    /// Whether deploys pause uptime mail: `on`, `off`, or `default` (inherit the team).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pause_alerts_during_deploy: Option<String>,
}

impl UpdateProject {
    /// The build settings it changes, with what each becomes.
    pub fn build_changes(&self) -> Vec<(weft_domain::BuildSetting, &str)> {
        use weft_domain::BuildSetting::{Build, Dev, Dockerfile, Install, Node, Output};
        [
            (Install, &self.install_command),
            (Build, &self.build_command),
            (Output, &self.output_directory),
            (Dev, &self.dev_command),
            (Dockerfile, &self.dockerfile_path),
            (Node, &self.node_version),
        ]
        .into_iter()
        .filter_map(|(setting, value)| value.as_deref().map(|value| (setting, value)))
        .collect()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct ProjectView {
    pub id: String,
    pub name: String,
    pub repo: String,
    /// Where in the repository the project lives; absent for the repository's root.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub root_directory: Option<String>,
    /// The branch whose deploys go to production; `main` from a control plane older than decision 0065.
    #[serde(default = "main_branch")]
    pub production_branch: String,
    /// Whether non-production branch pushes create preview deployments; `true` from a control plane that does
    /// not say.
    #[serde(default = "branch_previews_on")]
    pub branch_previews_enabled: bool,
    /// Whether GitHub pushes create deployments; `true` from a control plane that does not say (decision 0203).
    #[serde(default = "auto_deploy_on")]
    pub auto_deploy: bool,
    /// Whether a Dockerfile deploy runs as a worker only; `false` from a control plane that does not say
    /// (decision 0206).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub worker_only: bool,
    /// Whether production down/up is mailed; `true` from a control plane that does not say (decision 0197).
    #[serde(default = "alerts_on", skip_serializing_if = "Clone::clone")]
    pub uptime_alerts_enabled: bool,
    /// Whether recovery mails are sent after a mailed down; `true` when omitted.
    #[serde(default = "alerts_on", skip_serializing_if = "Clone::clone")]
    pub uptime_recovery_alerts: bool,
    /// Per-project downtime delay override in seconds; absent means the team's default.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub downtime_alert_delay_seconds: Option<u32>,
    /// Per-project deploy-pause override; absent means the team's default.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pause_alerts_during_deploy: Option<bool>,
    /// Where production is served: its verified custom domain when it has one (the shortest, then the first by
    /// name), else `https://<project>-<scope>.<platform domain>`, such as `https://shop-r7yy2576.apps.example.com`;
    /// for a private project, where its networks reach it, `http://<project>.internal`.
    pub url: String,
    /// No public address (decision 0167): visitors are answered 404 on its names, and only the projects in its
    /// networks reach it, at `url`.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub private: bool,
    /// When its previews and production freeze once nobody opens them; absent from a control plane older than
    /// decision 0051.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub freeze: Option<FreezeView>,
    /// How much memory its production and its previews get; absent from a control plane older than the setting (decision
    /// 0257).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub memory: Option<crate::MemoryView>,
    /// Its own build settings, each where it sets one (decision 0098): used where the repository's configuration
    /// leaves the same setting unset. Absent when it sets none.
    #[serde(default, skip_serializing_if = "weft_domain::ProjectBuild::is_empty")]
    #[schema(value_type = crate::schemas::ProjectBuildShape)]
    pub build: weft_domain::ProjectBuild,
    /// Milliseconds since the Unix epoch.
    pub created_at: u64,
    /// The deployment production serves, once one has been promoted (`projects.list`, `projects.get`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub production: Option<crate::DeploymentView>,
    /// The newest deployment, of any branch, when production does not serve it: a build under way, one that
    /// failed, or a preview.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub newest: Option<crate::DeploymentView>,
    /// Why the project is taken down, while it is (decision 0089): its names are out of DNS and nothing serves it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub taken_down: Option<crate::TakedownView>,
    /// That its team stopped it, until it is started again (decision 1829); absent for one that is not stopped
    /// (`projects.list`, `projects.get`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stopped: Option<crate::StoppedView>,
}

/// When a project's apps freeze, as it stands: each environment's setting (minutes, `never` or `default`), and
/// what that comes to in idle minutes on this platform, absent when it stays on.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct FreezeView {
    pub previews: String,
    pub production: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub previews_after_minutes: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub production_after_minutes: Option<u64>,
    /// What `default` comes to for previews on this platform, whatever the project chose: the operator's idle
    /// minutes, absent when previews stay on unless a project says otherwise. Production's default is always on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_previews_after_minutes: Option<u64>,
}

fn main_branch() -> String {
    weft_domain::DEFAULT_PRODUCTION_BRANCH.to_owned()
}

fn branch_previews_on() -> bool {
    true
}

fn auto_deploy_on() -> bool {
    true
}

fn alerts_on() -> bool {
    true
}

impl ProjectView {
    /// `previews_default` is the platform's for previews, in idle seconds (`None`: previews stay on).
    pub fn of(project: &Project, platform_domain: &str, previews_default: Option<u64>) -> Self {
        let policy = &project.freeze;
        Self {
            id: project.id.to_string(),
            name: project.name.to_string(),
            repo: project.repo.to_string(),
            root_directory: project.root.as_ref().map(ToString::to_string),
            production_branch: project.production_branch.clone(),
            branch_previews_enabled: project.branch_previews_enabled,
            auto_deploy: project.auto_deploy,
            worker_only: project.worker_only,
            uptime_alerts_enabled: project.uptime_alerts_enabled,
            uptime_recovery_alerts: project.uptime_recovery_alerts,
            downtime_alert_delay_seconds: project.downtime_alert_delay_seconds,
            pause_alerts_during_deploy: project.pause_alerts_during_deploy,
            url: if project.access.private {
                crate::internal_url(project)
            } else {
                format!(
                    "https://{}",
                    production_host(&project.name, &weft_domain::project_scope(&project.id), platform_domain)
                )
            },
            private: project.access.private,
            freeze: Some(FreezeView {
                previews: policy.previews.to_string(),
                production: policy.production.to_string(),
                previews_after_minutes: policy.after_minutes(EnvTarget::Preview, previews_default),
                production_after_minutes: policy.after_minutes(EnvTarget::Production, previews_default),
                default_previews_after_minutes: previews_default.map(|seconds| seconds.div_ceil(60)),
            }),
            memory: Some(crate::MemoryView::of(&project.memory)),
            build: project.build.clone(),
            created_at: project.created_at.as_millis(),
            production: None,
            newest: None,
            taken_down: None,
            stopped: None,
        }
    }

    /// Shows production at `domain`, the project's verified custom domain, unless the project is private (decision
    /// 0167): its own address, and that of the deployment production serves.
    pub fn serve_at(&mut self, domain: &str) {
        if self.private {
            return;
        }
        self.url = format!("https://{domain}");
        if let Some(production) = self.production.as_mut().filter(|d| d.production) {
            production.serve_at(domain);
        }
    }
}

/// What `projects.delete` did.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct ProjectDeleted {
    /// The project's name, free again for a new project.
    pub name: String,
    /// The custom domains that pointed at it, which now point at nothing: their DNS records are removed by hand.
    pub domains: Vec<String>,
}
