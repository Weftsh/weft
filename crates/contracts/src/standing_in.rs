//! A deployment served in another's place (decision 0222), on the wire: while production's server has no build of the
//! deployment production was pointed at, it goes on serving the one it served before, and its agent says so with what
//! else it says of its apps (decision 0097), for the deployment production points at to show.

use serde::{Deserialize, Serialize};
use weft_domain::{RevisionId, SaidReason, ServerApp, ServerApps, StandsInFor};

use crate::bounded::Name;

/// The deployment an app is served in place of, as its server's agent says it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct ReportedStandIn {
    /// The deployment production points at, which the server is to build first.
    #[schema(value_type = String)]
    pub revision: Name,
    /// Why its last build there failed; absent until one has. It is built again all the same.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(value_type = Option<String>)]
    pub failed: Option<SaidReason>,
}

impl ReportedStandIn {
    /// As the control plane keeps it; none for what names no deployment.
    pub fn kept(self) -> Option<StandsInFor> {
        let revision = RevisionId::parse(&self.revision).ok()?.to_string();
        Some(StandsInFor { revision, failed: self.failed })
    }
}

/// On the deployment production points at, what production's server serves until it has its build (decision 0222).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct MovingOverView {
    /// The server that has no build of this deployment yet.
    pub server: String,
    /// The deployment it goes on serving until then; absent in the answer to a promote, before the server has said.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub serves: Option<String>,
    /// Why its last build of this deployment failed; it tries again, and goes on serving `serves` meanwhile.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub failed: Option<String>,
}

impl MovingOverView {
    /// What `words` say of each server that serves another deployment of `project` in place of `revision`. Every one of
    /// them: what the first says does not hold for the others, nor for all of production.
    pub fn all(words: &[ServerApps], project: &weft_domain::ProjectId, revision: &str) -> Vec<Self> {
        let behind = words.iter().filter_map(|word| {
            let (app, stands_in) = word.apps.iter().find_map(|app| standing_in(app, project, revision))?;
            Some(Self {
                server: word.server.to_string(),
                serves: Some(app.revision.clone()),
                failed: stands_in.failed.as_ref().map(ToString::to_string),
            })
        });
        behind.collect()
    }
}

fn standing_in<'a>(
    app: &'a ServerApp,
    project: &weft_domain::ProjectId,
    revision: &str,
) -> Option<(&'a ServerApp, &'a StandsInFor)> {
    let stands_in = app.stands_in_for.as_ref()?;
    (app.project == *project && stands_in.revision == revision).then_some((app, stands_in))
}

#[cfg(test)]
mod tests {
    use weft_domain::{Awake, ProjectId, ServerId, ServerTls, Timestamp};

    use super::*;

    #[test]
    fn names_every_server_that_serves_another_deployment_in_this_ones_place() {
        let app = |revision: &str, stands_in_for| ServerApp {
            project: ProjectId::parse("prj_1").unwrap(),
            revision: revision.to_owned(),
            awake: Awake::Running,
            last_visit: None,
            freeze_after: None,
            stands_in_for,
            over_memory: None,
        };
        let word = |server: &str, apps| ServerApps {
            server: ServerId::parse(server).unwrap(),
            at: Timestamp::from_millis(0),
            apps,
            tls: ServerTls::default(),
        };
        let held =
            StandsInFor { revision: "rev_2".to_owned(), failed: Some("npm run build exited 1".into()) };
        let yet = StandsInFor { failed: None, ..held.clone() };
        let words = [
            word("srv_a", vec![app("rev_9", None)]),
            word("srv_b", vec![app("rev_1", Some(held))]),
            word("srv_c", vec![app("rev_0", Some(yet))]),
        ];
        let all =
            |project, revision| MovingOverView::all(&words, &ProjectId::parse(project).unwrap(), revision);
        let said = |server: &str, serves: &str, failed: Option<&str>| MovingOverView {
            server: server.to_owned(),
            serves: Some(serves.to_owned()),
            failed: failed.map(str::to_owned),
        };
        let both = [said("srv_b", "rev_1", Some("npm run build exited 1")), said("srv_c", "rev_0", None)];
        assert_eq!(all("prj_1", "rev_2"), both, "each with what it serves");
        assert_eq!(all("prj_1", "rev_1"), [], "the one served is not waited for");
        assert_eq!(all("prj_2", "rev_2"), [], "another project's");
    }

    #[test]
    fn a_word_that_names_no_deployment_is_not_kept() {
        let said = |revision: &str| ReportedStandIn { revision: revision.into(), failed: None }.kept();
        assert_eq!((said("../rev"), said("")), (None, None));
        assert_eq!(said("rev_2").map(|held| held.revision).as_deref(), Some("rev_2"));
    }
}
