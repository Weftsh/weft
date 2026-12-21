//! Projects on the wire.

use serde::{Deserialize, Serialize};
use weft_domain::{EnvTarget, Project, production_host};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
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
    /// Where production is served: its verified custom domain when it has one (the shortest, then the first by
    /// name), else `https://<project>.<platform domain>`; for a private project, where its networks reach it,
    /// `http://<project>.internal`.
    pub url: String,
    /// No public address (decision 0167): visitors are answered 404 on its names, and only the projects in its
    /// networks reach it, at `url`.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub private: bool,
    /// When its previews and production freeze once nobody opens them; absent from a control plane older than
    /// decision 0051.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub freeze: Option<FreezeView>,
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
            build: project.build.clone(),
            created_at: project.created_at.as_millis(),
            production: None,
            newest: None,
            taken_down: None,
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

/// A server, as `weft servers list` shows it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct ServerView {
    pub id: String,
    pub agent_version: String,
    /// `online`, `offline` when its agent has not called for a minute, `not installed` for a server
    /// connected over SSH whose agent has never called, `draining` while it is being taken out, or `removed`.
    pub status: String,
    /// Where it is reached over SSH, for a server connected that way.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub host: Option<String>,
    pub first_seen: u64,
    /// When its agent last called; 0 when it never has (a server not installed yet, still being made, or removed
    /// before either).
    pub last_seen: u64,
    /// Its memory, as its agent last said.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub memory_mb: Option<u64>,
    /// Its public address, as its agent last said: where DNS points the names of its apps.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub address: Option<String>,
    /// What the apps placed on it set aside.
    #[serde(default)]
    pub reserved_mb: u64,
    /// The apps placed on it: `shop`, or `shop previews`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub apps: Vec<String>,
    /// What it takes: `prod`, `preview`, `build`. Absent for a server whose agent has not called in.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub labels: Vec<String>,
    /// For a server connected over SSH and not installed yet: the command that adds Weft's key to it, as
    /// `servers.connect` said, so it can be found again.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub add_key: Option<String>,
    /// For a server connected over SSH: `held` while Weft holds a key for it, `revoked` once `servers.revoke_key`
    /// made it hold none. Absent for a server Weft made in a cloud.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ssh_key: Option<String>,
    /// The moves under way onto it or off it, oldest first (decision 0071). A move booked onto it holds its room in
    /// `reserved_mb` until the app is placed there.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub moving: Vec<crate::MoveView>,
    /// The custom domains it still forwards after a production with them moved off it, each with the record it
    /// needs at the server production runs on now: until that record changes, they reach production through this
    /// server, so it is kept.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub forwards: Vec<crate::DomainView>,
    /// How many of the apps it serves run, idle, sleep or wake, as it last said (decision 0097): absent when it has
    /// not said in the last three minutes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub states: Option<crate::StatesView>,
    /// How many more productions or projects' previews its free memory holds, by what placement sets aside (decision
    /// 0097): absent when its memory is not known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub room: Option<crate::RoomView>,
    /// A live multi-step timeline while the server is being made or installed (decision 0194).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timeline: Option<crate::TimelineView>,
}

/// `servers.label`'s input.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct LabelServer {
    /// `prod`, `preview` or `build`, comma separated.
    pub labels: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct ConnectServer {
    /// A host name or IP address.
    pub host: String,
    /// The user to connect as [default: root].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub user: Option<String>,
    /// The SSH port [default: 22].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub port: Option<String>,
}

/// A server connected over SSH (decision 0016): the key to add to it, and how to install Weft on it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct ServerConnected {
    pub id: String,
    /// `user@host:port`.
    pub ssh: String,
    /// The public half of the key made for this server, for its `authorized_keys`.
    pub public_key: String,
    /// The command that adds it, run from a machine that can reach the server already.
    pub add_key: String,
    /// The command that installs Weft on it.
    pub install: String,
}

/// The script that installs Weft on one server; it holds the agent's token, so it is shown only to members.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct InstallScript {
    pub id: String,
    pub script: String,
}

/// Weft installed on a server over SSH: what the server is, and what the install said.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct ServerInstalled {
    pub id: String,
    /// As the system names itself: `Ubuntu 24.04 LTS`.
    pub system: String,
    /// `x86_64` or `aarch64`.
    pub arch: String,
    /// What is fine to install on, but worth knowing.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub warnings: Vec<String>,
    /// What the install script printed.
    pub log: String,
}

/// A server removed from its team (decision 0063): its key reaches nothing now, and Weft holds no way into it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct ServerRemoved {
    pub id: String,
    /// Whether Weft took itself off the server over SSH: its agent, router, apps and all they kept.
    pub taken_off: bool,
    /// When Weft could not, though it was installed there: why, and what to run on the server instead. When it
    /// could, but not take its SSH key's line out of `authorized_keys`: that line, to take out by hand.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub left: Option<String>,
    /// Custom domains that still reached a production by this server's address, which it forwarded to where
    /// production runs now until it was removed (decision 0071): each with the record to make there, by hand at the
    /// domain's DNS provider. None while that server has no address.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub repoint: Vec<crate::DomainView>,
}

/// What `servers.install` may be given: a one-time password for the user Weft connects as, which Weft signs in
/// with once to add its own key and never keeps (decision 0070). The CLI reads it from `WEFT_SSH_PASSWORD` or one
/// piped line, never from its arguments.
#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct InstallServer {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub password: Option<String>,
}

impl std::fmt::Debug for InstallServer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("InstallServer")
            .field("password", &self.password.as_ref().map(|_| "<hidden>"))
            .finish()
    }
}

/// A server's SSH key rotated (decision 0070): Weft holds a new one, and the server lets it in.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct KeyRotated {
    pub id: String,
    /// Weft's new public key for the server.
    pub public_key: String,
    /// When Weft held no key to put the new one on with (it was revoked): the command that adds it, to run by hand.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub add_key: Option<String>,
    /// When the old key could not be taken off the server: why, and its line to remove by hand.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub left: Option<String>,
}

/// A server's SSH key revoked (decision 0070): Weft holds none for it now, and its agent carries on over its own
/// connection.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct KeyRevoked {
    pub id: String,
    /// Whether the key was taken off the server as well.
    pub taken_off: bool,
    /// When it could not be: why, and its line to remove by hand. Neither this nor `taken_off` when Weft held no
    /// key for the server already.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub left: Option<String>,
}

/// What `projects.delete` did.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct ProjectDeleted {
    /// The project's name, free again for a new project.
    pub name: String,
    /// The custom domains that pointed at it, which now point at nothing: their DNS records are removed by hand.
    pub domains: Vec<String>,
}
