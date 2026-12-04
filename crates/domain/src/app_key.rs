//! An app's own key, `WEFT_TOKEN` (decision 0057): it names the team, project and environment it was given to,
//! and carries the control plane's signature over all three. Making and checking the signature is a port's job;
//! what is signed, how a key is written, and what it may do are decided here.

use crate::env::EnvTarget;
use crate::ids::TeamId;
use crate::names::ProjectSlug;

/// Who an app key says its holder is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppKey {
    pub team: TeamId,
    pub project: ProjectSlug,
    pub environment: EnvTarget,
}

/// The first part of every key, so a key is known by sight and told apart from a server's (`wsa1`).
const KIND: &str = "wak1";

/// The variables every build and app is given beside its project's own: its key, where the control plane's API
/// is, and which project it is; the names the CLI reads. `WEFT_*` names are the platform's, so no variable of a
/// project's own can take one.
pub const KEY_VARIABLE: &str = "WEFT_TOKEN";
pub const API_VARIABLE: &str = "WEFT_API_URL";
pub const PROJECT_VARIABLE: &str = "WEFT_PROJECT";
/// Of those, the ones whose values are no secret, and so are left in logs.
pub const PLAIN_VARIABLES: [&str; 2] = [API_VARIABLE, PROJECT_VARIABLE];

/// What an app key was asked to do, as its operation reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AppAsks<'a> {
    /// Queue a background job for this project.
    Jobs { project: &'a str },
    /// Put, read, list or remove this project's blobs (decision 0058).
    Blobs { project: &'a str },
    /// Anything else.
    Other,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum AppRefused {
    #[error("an app's key (WEFT_TOKEN) may only queue background jobs and keep blobs for its own project")]
    NotForApps,
    #[error("an app's key (WEFT_TOKEN) is {0}'s: it may not act for another project")]
    OtherProject(String),
    #[error("background jobs run in production, so a preview's key (WEFT_TOKEN) cannot queue them")]
    Preview,
    #[error(
        "blobs are production's files, and a preview runs any branch's code, so a preview's key (WEFT_TOKEN) cannot \
         reach them"
    )]
    PreviewBlobs,
}

impl AppKey {
    /// What the control plane signs: what it is for, then the team, project and environment, so a signature
    /// made for anything else (a server's key) never reads as an app's.
    pub fn message(&self) -> Vec<u8> {
        format!("weft app key v1\n{}\n{}\n{}", self.team, self.project, self.environment.as_str())
            .into_bytes()
    }

    /// The key as the app holds it: `wak1.<team>.<project>.<environment>.<signature in hex>`. None of the
    /// three ever holds a dot.
    pub fn write(&self, signature: &[u8]) -> String {
        let hex: String = signature.iter().map(|byte| format!("{byte:02x}")).collect();
        format!("{KIND}.{}.{}.{}.{hex}", self.team, self.project, self.environment.as_str())
    }

    /// The names a key carries and its signature, or `None` for anything not written as an app key. Whether
    /// the signature is the control plane's is for the caller to check.
    pub fn read(key: &str) -> Option<(Self, Vec<u8>)> {
        let mut parts = key.split('.');
        let (kind, team, project, environment, hex) =
            (parts.next()?, parts.next()?, parts.next()?, parts.next()?, parts.next()?);
        if kind != KIND || parts.next().is_some() || hex.is_empty() || hex.len() % 2 != 0 {
            return None;
        }
        let signature = hex
            .as_bytes()
            .chunks(2)
            .map(|pair| u8::from_str_radix(std::str::from_utf8(pair).ok()?, 16).ok())
            .collect::<Option<Vec<u8>>>()?;
        let key = Self {
            team: TeamId::parse(team).ok()?,
            project: ProjectSlug::parse(project).ok()?,
            environment: EnvTarget::parse(environment).ok()?,
        };
        Some((key, signature))
    }

    /// Whether this key may do what it asks: queue jobs for its own project and keep its blobs, from production.
    /// Nothing else.
    pub fn allows(&self, asks: AppAsks<'_>) -> Result<(), AppRefused> {
        let (project, from_preview) = match asks {
            AppAsks::Other => return Err(AppRefused::NotForApps),
            AppAsks::Jobs { project } => (project, AppRefused::Preview),
            AppAsks::Blobs { project } => (project, AppRefused::PreviewBlobs),
        };
        if project != self.project.as_str() {
            return Err(AppRefused::OtherProject(self.project.to_string()));
        }
        if self.environment != EnvTarget::Production {
            return Err(from_preview);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(team: &str, project: &str, environment: EnvTarget) -> AppKey {
        AppKey {
            team: TeamId::parse(team).unwrap(),
            project: ProjectSlug::parse(project).unwrap(),
            environment,
        }
    }

    #[test]
    fn reads_back_the_names_and_signature_it_was_written_with() {
        let written = key("team_a", "shop", EnvTarget::Production).write(&[0x00, 0xab, 0xff]);
        assert_eq!(written, "wak1.team_a.shop.production.00abff");
        let read = AppKey::read(&written);
        assert_eq!(read, Some((key("team_a", "shop", EnvTarget::Production), vec![0x00, 0xab, 0xff])));
    }

    #[test]
    fn signs_the_team_project_and_environment_so_none_can_be_swapped() {
        let one = key("team_a", "shop", EnvTarget::Production).message();
        assert_ne!(one, key("team_b", "shop", EnvTarget::Production).message());
        assert_ne!(one, key("team_a", "blog", EnvTarget::Production).message());
        assert_ne!(one, key("team_a", "shop", EnvTarget::Preview).message());
        let server = crate::server_key::ServerKey {
            team: TeamId::parse("team_a").unwrap(),
            server: crate::ids::ServerId::parse("shop").unwrap(),
        };
        assert_ne!(one, server.message(), "a server's signature never reads as an app's");
    }

    #[test]
    fn reads_nothing_that_is_not_written_as_an_app_key() {
        for text in [
            "",
            "wsa1.team_a.srv_1.00",
            "wak1.team_a.shop.production",
            "wak1.team_a.shop.production.",
            "wak1.team_a.shop.production.abc",
            "wak1.team_a.shop.production.zz",
            "wak1.team_a.shop.production.00.00",
            "wak1.team_a.shop.staging.00",
            "wak1.team_a.Shop.production.00",
            "wak2.team_a.shop.production.00",
        ] {
            assert_eq!(AppKey::read(text), None, "{text}");
        }
    }

    #[test]
    fn queues_its_own_projects_jobs_from_production_and_nothing_else() {
        let production = key("team_a", "shop", EnvTarget::Production);
        assert_eq!(production.allows(AppAsks::Jobs { project: "shop" }), Ok(()));
        assert_eq!(
            production.allows(AppAsks::Jobs { project: "blog" }),
            Err(AppRefused::OtherProject("shop".to_owned()))
        );
        assert_eq!(production.allows(AppAsks::Other), Err(AppRefused::NotForApps));
        let preview = key("team_a", "shop", EnvTarget::Preview);
        assert_eq!(preview.allows(AppAsks::Jobs { project: "shop" }), Err(AppRefused::Preview));
    }

    #[test]
    fn keeps_its_own_projects_blobs_from_production_and_never_a_previews_or_another_projects() {
        let production = key("team_a", "shop", EnvTarget::Production);
        assert_eq!(production.allows(AppAsks::Blobs { project: "shop" }), Ok(()));
        assert_eq!(
            production.allows(AppAsks::Blobs { project: "blog" }),
            Err(AppRefused::OtherProject("shop".to_owned()))
        );
        let preview = key("team_a", "shop", EnvTarget::Preview);
        let refused = preview.allows(AppAsks::Blobs { project: "shop" });
        assert_eq!(refused, Err(AppRefused::PreviewBlobs));
        assert!(refused.unwrap_err().to_string().contains("any branch's code"));
    }
}
