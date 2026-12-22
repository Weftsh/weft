//! Moving a project from Vercel, on the wire (decision 0015).

use serde::{Deserialize, Serialize};

use crate::{DomainView, ProjectView};

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(deny_unknown_fields)]
pub struct ImportVercel {
    /// The Vercel project's name or id.
    pub vercel_project: String,
    /// A Vercel token, used for this import and never kept.
    pub vercel_token: String,
    /// The Vercel team the project is under, when it is not the token's own account.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vercel_team: Option<String>,
    /// The Weft project to make or add to; the Vercel project's name when absent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
}

/// Without the token: whoever reads a log would hold it.
impl std::fmt::Debug for ImportVercel {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let Self { vercel_project, vercel_token: _, vercel_team, name } = self;
        f.debug_struct("ImportVercel")
            .field("vercel_project", vercel_project)
            .field("vercel_team", vercel_team)
            .field("name", name)
            .finish_non_exhaustive()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct ImportReport {
    pub project: ProjectView,
    /// False when the Weft project was there already, and the import added to it.
    pub created: bool,
    /// The variables set, by name.
    pub variables: Vec<String>,
    pub domains: Vec<String>,
    /// The build settings made on Vercel's dashboard, carried over as the project's own (decision 0098).
    #[serde(default, skip_serializing_if = "weft_domain::ProjectBuild::is_empty")]
    #[schema(value_type = crate::schemas::ProjectBuildShape)]
    pub build: weft_domain::ProjectBuild,
    /// What was not carried over, with what to do instead.
    pub not_carried_over: Vec<String>,
    /// Each domain the import added, with the record it needs to reach production and where DNS points it now:
    /// the steps of the switch from Vercel to Weft (decision 0098). Nothing is changed at the owner's DNS provider.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub switch: Vec<DomainView>,
}
