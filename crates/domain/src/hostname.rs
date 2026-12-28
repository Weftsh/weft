//! The hostnames apps are served on, and reading them back at the router.
//!
//! Production: `<project>-<scope>.<platform-domain>`. Preview: `<branch>--<project>-<scope>.<previews-domain>`,
//! one DNS label, so a single wildcard certificate covers every preview. The scope is eight characters from
//! the project id, so two teams' projects of the same name never share a host (decision 0195).

use crate::env::EnvTarget;
use crate::ids::{ProjectId, RevisionId};
use crate::names::{BranchLabel, ProjectSlug, SEPARATOR, is_project_scope, project_scope};
use crate::revision::Revision;

/// The first DNS label of a preview hostname: which branch of which project, and that project's scope.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct PreviewLabel {
    pub branch: BranchLabel,
    pub project: ProjectSlug,
    pub scope: String,
}

impl PreviewLabel {
    /// Reads `<branch>--<project>-<scope>`. Anything else is not a preview label.
    pub fn parse(label: &str) -> Option<Self> {
        let (branch, rest) = label.split_once(SEPARATOR)?;
        let (project, scope) = split_scoped(rest)?;
        Some(Self { branch: BranchLabel::parse_label(branch)?, project, scope })
    }

    /// Reads a full hostname under `previews_domain`, ignoring case and a trailing dot.
    pub fn from_host(host: &str, previews_domain: &str) -> Option<Self> {
        let host = host.trim_end_matches('.').to_ascii_lowercase();
        let label = host.strip_suffix(&previews_domain.to_ascii_lowercase())?.strip_suffix('.')?;
        if label.contains('.') {
            return None;
        }
        Self::parse(label)
    }
}

impl std::fmt::Display for PreviewLabel {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}{SEPARATOR}{}-{}", self.branch, self.project, self.scope)
    }
}

/// A production hostname's first label: `<project>-<scope>`.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ProductionLabel {
    pub project: ProjectSlug,
    pub scope: String,
}

impl ProductionLabel {
    pub fn parse(label: &str) -> Option<Self> {
        let (project, scope) = split_scoped(label)?;
        Some(Self { project, scope })
    }

    /// Reads a full hostname under `platform_domain`, ignoring case and a trailing dot.
    pub fn from_host(host: &str, platform_domain: &str) -> Option<Self> {
        let host = host.trim_end_matches('.').to_ascii_lowercase();
        let label = host.strip_suffix(&platform_domain.to_ascii_lowercase())?.strip_suffix('.')?;
        if label.contains('.') {
            return None;
        }
        Self::parse(label)
    }
}

impl std::fmt::Display for ProductionLabel {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}-{}", self.project, self.scope)
    }
}

/// Splits `<project>-<scope>`: the scope is the last eight characters after a hyphen.
fn split_scoped(label: &str) -> Option<(ProjectSlug, String)> {
    let (project, scope) = label.rsplit_once('-')?;
    if !is_project_scope(scope) {
        return None;
    }
    Some((ProjectSlug::parse(project).ok()?, scope.to_owned()))
}

pub fn preview_host(
    branch: &BranchLabel,
    project: &ProjectSlug,
    scope: &str,
    previews_domain: &str,
) -> String {
    format!("{branch}{SEPARATOR}{project}-{scope}.{previews_domain}")
}

pub fn production_host(project: &ProjectSlug, scope: &str, platform_domain: &str) -> String {
    format!("{project}-{scope}.{platform_domain}")
}

/// The domains whose names Weft gives out: the platform domain (production) and the previews domain.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OurDomains<'a> {
    pub platform: &'a str,
    pub previews: &'a str,
}

impl OurDomains<'_> {
    /// Whether `name` is one Weft gives out: one label under the platform domain or the previews domain.
    /// Anything else (the domains themselves, a name two labels down, a custom domain) is never Weft's to
    /// publish or remove.
    pub fn holds(&self, name: &str) -> bool {
        let name = name.trim_end_matches('.').to_ascii_lowercase();
        [self.platform, self.previews].iter().any(|domain| {
            let domain = domain.trim_end_matches('.').to_ascii_lowercase();
            name.strip_suffix(&domain)
                .and_then(|rest| rest.strip_suffix('.'))
                .is_some_and(|label| !label.is_empty() && !label.contains('.'))
        })
    }
}

/// A name an app answers on Weft's own domains, and the build it serves there.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppName {
    pub host: String,
    pub environment: EnvTarget,
    pub revision: RevisionId,
    /// The app whose process serves the name, and so where it is placed: one of those its revision runs as
    /// (`Revision::runs_as`). A build of the production branch is production's at its preview name too (one process,
    /// decision 0051), wherever previews are placed.
    pub runs_as: EnvTarget,
}

/// The names `project` answers on Weft's domains: on the platform domain the build production serves, while
/// it serves one, and on the previews domain the newest build of each branch that its name may reach
/// (`Revision::answers_for_its_branch`; `revisions` newest first). Branches whose names make the same label share it, and the newest build of any of them has it. A branch of two
/// characters answers at the address it had before too (`BranchLabel::given_before`), after the one it has.
pub fn app_names(
    project: &ProjectSlug,
    id: &ProjectId,
    production: Option<&RevisionId>,
    revisions: &[Revision],
    domains: OurDomains<'_>,
) -> Vec<AppName> {
    let scope = project_scope(id);
    let live = production.map(|revision| AppName {
        host: production_host(project, &scope, domains.platform),
        environment: EnvTarget::Production,
        revision: revision.clone(),
        runs_as: EnvTarget::Production,
    });
    let previews = newest_of_each_branch(revisions).map(|(label, revision)| AppName {
        host: preview_host(&label, project, &scope, domains.previews),
        environment: EnvTarget::Preview,
        revision: revision.id.clone(),
        runs_as: revision.environment,
    });
    live.into_iter().chain(previews).collect()
}

/// The deployments routing tables name of one app, a project's production or its previews, by what `app_names` serves
/// there. None: no agent sees the app, wherever it is placed.
pub fn routed_as<'a>(
    app: EnvTarget,
    production: Option<&RevisionId>,
    revisions: &'a [Revision],
) -> Vec<&'a Revision> {
    let live = revisions.iter().find(|r| app == EnvTarget::Production && Some(&r.id) == production);
    let previews = newest_of_each_branch(revisions).map(|(_, revision)| revision);
    let mut routed: Vec<_> = live.into_iter().chain(previews.filter(|r| r.environment == app)).collect();
    // A branch at two addresses is one deployment.
    routed.dedup_by(|a, b| a.id == b.id);
    routed
}

/// Whether an app `routed` as these (`routed_as`) has its only build on the server it runs on for good (decision 0071):
/// one came from a folder, so it has no commit another server could build, and the team has no `bucket` to take it from.
/// `None` when that hangs on the bucket, and whether the team has one could not be read. `Some(false)` says that another
/// server may get it, not that the bucket holds it: a look goes by this, and a booking asks the bucket.
pub fn only_build_here(bucket: Option<bool>, routed: &[&Revision]) -> Option<bool> {
    if routed.iter().all(|revision| revision.commit.is_some()) {
        return Some(false);
    }
    bucket.map(|connected| !connected)
}

/// The newest build of each branch that its name may reach (`revisions` newest first), by each label the branch answers at.
pub(crate) fn newest_of_each_branch(
    revisions: &[Revision],
) -> impl Iterator<Item = (BranchLabel, &Revision)> {
    let mut seen = std::collections::BTreeSet::new();
    let labels = |branch: &str| {
        std::iter::once(BranchLabel::from_branch(branch)).chain(BranchLabel::given_before(branch))
    };
    let reachable = revisions.iter().filter(|r| r.answers_for_its_branch());
    reachable
        .flat_map(move |revision| labels(&revision.branch).map(move |label| (label, revision)))
        .filter(move |(label, _)| seen.insert(label.clone()))
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;
    use crate::alias::RevisionStatus;
    use crate::names::SCOPE_LEN;

    fn project(name: &str) -> ProjectSlug {
        ProjectSlug::parse(name).unwrap()
    }

    fn id(text: &str) -> ProjectId {
        ProjectId::parse(text).unwrap()
    }

    #[test]
    fn builds_a_scoped_production_host() {
        let scope = project_scope(&id("prj_k3vq9x2m7d4ha8nf"));
        assert_eq!(scope.len(), SCOPE_LEN);
        assert_eq!(production_host(&project("shop"), &scope, "weft.cx"), format!("shop-{scope}.weft.cx"));
    }

    #[test]
    fn builds_a_preview_host_inside_one_dns_label() {
        let scope = project_scope(&id("prj_k3vq9x2m7d4ha8nf"));
        let host = preview_host(
            &BranchLabel::from_branch("feature/login"),
            &project("shop"),
            &scope,
            "preview.weft.cx",
        );
        assert_eq!(host, format!("feature-login--shop-{scope}.preview.weft.cx"));
        assert!(host.split('.').next().unwrap().len() <= 63);
    }

    #[test]
    fn reads_a_preview_host_back() {
        let scope = project_scope(&id("prj_k3vq9x2m7d4ha8nf"));
        let host = format!("Feature-Login--Shop-{scope}.preview.weft.cx.");
        let label = PreviewLabel::from_host(&host, "preview.weft.cx").unwrap();
        assert_eq!(label.branch.as_str(), "feature-login");
        assert_eq!(label.project.as_str(), "shop");
        assert_eq!(label.scope, scope);
    }

    #[test]
    fn reads_a_production_host_back() {
        let scope = project_scope(&id("prj_1"));
        let host = format!("my-app-{scope}.weft.cx");
        let label = ProductionLabel::from_host(&host, "weft.cx").unwrap();
        assert_eq!(label.project.as_str(), "my-app");
        assert_eq!(label.scope, scope);
    }

    #[test]
    fn refuses_hosts_that_are_not_previews() {
        assert_eq!(PreviewLabel::from_host("shop.weft.app", "preview.weft.cx"), None);
        assert_eq!(PreviewLabel::from_host("a.b--shop-abcdefgh.preview.weft.cx", "preview.weft.cx"), None);
        assert_eq!(PreviewLabel::from_host("preview.weft.cx", "preview.weft.cx"), None);
        assert_eq!(PreviewLabel::from_host("noseparator.preview.weft.cx", "preview.weft.cx"), None);
        assert_eq!(PreviewLabel::from_host("evilpreview.weft.cx", "preview.weft.cx"), None);
        assert_eq!(PreviewLabel::from_host("feature--shop.preview.weft.cx", "preview.weft.cx"), None);
    }

    #[test]
    fn two_projects_of_the_same_name_get_different_scopes() {
        let a = project_scope(&id("prj_1"));
        assert_ne!(a, project_scope(&id("prj_2")));
        assert_eq!(a, project_scope(&id("prj_1")));
    }

    fn built(id: &str, branch: &str, status: RevisionStatus) -> Revision {
        Revision {
            id: RevisionId::parse(id).unwrap(),
            project: ProjectId::parse("prj_1").unwrap(),
            branch: branch.to_owned(),
            environment: crate::env::EnvTarget::for_branch(branch, "main"),
            commit: None,
            commit_message: None,
            status,
            failure: None,
            warnings: Vec::new(),
            running: None,
            smoke: None,
            github: None,
            promoted_from: None,
            stops: 0,
            removed: None,
            created_at: crate::time::Timestamp::from_millis(0),
        }
    }

    const OURS: OurDomains<'static> = OurDomains { platform: "weft.cx", previews: "preview.weft.cx" };

    fn hosts(names: &[AppName]) -> Vec<(&str, EnvTarget, &str, EnvTarget)> {
        names.iter().map(|n| (n.host.as_str(), n.environment, n.revision.as_str(), n.runs_as)).collect()
    }

    #[test]
    fn names_production_while_it_serves_a_build_and_each_branchs_newest_ready_build() {
        let project_id = id("prj_1");
        let scope = project_scope(&project_id);
        let production = format!("shop-{scope}.weft.cx");
        let preview = format!("feature-login--shop-{scope}.preview.weft.cx");
        let main_preview = format!("main--shop-{scope}.preview.weft.cx");
        // Newest first, as the store lists them.
        let removed = Some(crate::Removed { at: crate::Timestamp::from_millis(2), by: "ada".to_owned() });
        let revisions = [
            built("rev_5", "feature/login", RevisionStatus::Building),
            built("rev_4", "feature/login", RevisionStatus::Ready),
            built("rev_3", "Feature_Login", RevisionStatus::Ready),
            built("rev_2", "main", RevisionStatus::Failed),
            built("rev_1", "main", RevisionStatus::Ready),
            Revision { removed, ..built("rev_0", "docs", RevisionStatus::Ready) },
        ];
        let live = RevisionId::parse("rev_1").unwrap();
        assert_eq!(
            hosts(&app_names(&project("shop"), &project_id, Some(&live), &revisions, OURS)),
            [
                (production.as_str(), EnvTarget::Production, "rev_1", EnvTarget::Production),
                (preview.as_str(), EnvTarget::Preview, "rev_4", EnvTarget::Preview),
                // Production's build at its branch's preview name: production's process serves it.
                (main_preview.as_str(), EnvTarget::Preview, "rev_1", EnvTarget::Production),
            ]
        );
        let unlaunched = app_names(&project("shop"), &project_id, None, &revisions[..1], OURS);
        assert!(unlaunched.is_empty(), "nothing live and nothing ready: no names");
    }

    #[test]
    fn a_branchs_name_never_reaches_productions_build_of_its_promoted_preview() {
        let preview = built("rev_1", "feature", RevisionStatus::Ready);
        let production = Revision {
            environment: EnvTarget::Production,
            promoted_from: Some(preview.id.clone()),
            ..built("rev_2", "feature", RevisionStatus::Ready)
        };
        let revisions = [production, preview];
        let served = |live: Option<&RevisionId>| {
            let names = app_names(&project("shop"), &id("prj_1"), live, &revisions, OURS);
            names.iter().map(|n| (n.environment, n.revision.to_string())).collect::<Vec<_>>()
        };
        let its = (EnvTarget::Preview, "rev_1".to_owned());
        assert_eq!(
            served(Some(&revisions[0].id)),
            [(EnvTarget::Production, "rev_2".to_owned()), its.clone()]
        );
        assert_eq!(served(None), [its], "nor once production has left it");
    }

    #[test]
    fn every_name_is_served_by_an_app_its_revision_runs_as_whatever_production_was_pointed_at() {
        let revisions =
            [built("rev_2", "feature", RevisionStatus::Ready), built("rev_1", "main", RevisionStatus::Ready)];
        let (preview, production) = (EnvTarget::Preview, EnvTarget::Production);
        let runs = |live: Option<&RevisionId>| {
            for name in app_names(&project("shop"), &id("prj_1"), live, &revisions, OURS) {
                let revision = revisions.iter().find(|r| r.id == name.revision).unwrap();
                assert!(revision.runs_as(live).any(|app| app == name.runs_as), "{name:?}, live: {live:?}");
            }
            revisions.iter().map(|r| r.runs_as(live).collect::<Vec<_>>()).collect::<Vec<_>>()
        };
        assert_eq!(runs(None), [vec![preview], vec![production]]);
        assert_eq!(runs(Some(&revisions[1].id)), [vec![preview], vec![production]]);
        assert_eq!(runs(Some(&revisions[0].id)), [vec![preview, production], vec![production]], "promoted");
    }

    #[test]
    fn a_branch_of_two_characters_answers_at_the_address_it_had_before_too() {
        let project_id = id("prj_1");
        let scope = project_scope(&project_id);
        let revisions = [
            built("rev_3", "QA", RevisionStatus::Ready),
            built("rev_2", "qa", RevisionStatus::Ready),
            built("rev_1", "qa", RevisionStatus::Ready),
        ];
        let names = app_names(&project("shop"), &project_id, None, &revisions, OURS);
        let at = |label: &str| format!("{label}--shop-{scope}.preview.weft.cx");
        let given = |branch: &str| at(BranchLabel::from_branch(branch).as_str());
        let found: Vec<_> = names.iter().map(|n| (n.host.clone(), n.revision.as_str())).collect();
        // The two branches shared the old address, the newest build of either at it, as they still do.
        assert_eq!(found, [(given("QA"), "rev_3"), (at("qa"), "rev_3"), (given("qa"), "rev_2")]);
    }

    proptest! {
        #[test]
        fn preview_hosts_round_trip_and_are_labels_an_authority_certifies(
            branch in prop_oneof!["[a-zA-Z0-9_/]{1,4}", ".{0,80}"],
            name in "[a-z]([a-z0-9]|-[a-z0-9]){0,14}",
        ) {
            let (branch, project) = (BranchLabel::from_branch(&branch), project(&name));
            let scope = project_scope(&id("prj_k3vq9x2m7d4ha8nf"));
            let host = preview_host(&branch, &project, &scope, "previews.example");
            let label = host.split('.').next().unwrap();
            prop_assert!(label.len() <= 63 && !label.starts_with('-') && !label.ends_with('-'));
            // Hyphens third and fourth make a label a reserved one, which public authorities refuse to certify.
            prop_assert_ne!(label.get(2..4), Some("--"));
            let parsed = PreviewLabel::from_host(&host, "previews.example").unwrap();
            prop_assert_eq!(parsed, PreviewLabel { branch, project, scope });
        }
    }
}
