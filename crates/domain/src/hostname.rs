//! The hostnames apps are served on, and reading them back at the router.
//!
//! Production: `<project>.<platform-domain>`. Preview: `<branch>--<project>.<previews-domain>`, one DNS
//! label, so a single wildcard certificate covers every preview.

use crate::alias::RevisionStatus;
use crate::env::EnvTarget;
use crate::ids::RevisionId;
use crate::names::{BranchLabel, ProjectSlug, SEPARATOR};
use crate::revision::Revision;

/// The first DNS label of a preview hostname: which branch of which project.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct PreviewLabel {
    pub branch: BranchLabel,
    pub project: ProjectSlug,
}

impl PreviewLabel {
    /// Reads `<branch>--<project>`. Anything else is not a preview label.
    pub fn parse(label: &str) -> Option<Self> {
        let (branch, project) = label.split_once(SEPARATOR)?;
        Some(Self { branch: BranchLabel::parse_label(branch)?, project: ProjectSlug::parse(project).ok()? })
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
        write!(f, "{}{SEPARATOR}{}", self.branch, self.project)
    }
}

pub fn preview_host(branch: &BranchLabel, project: &ProjectSlug, previews_domain: &str) -> String {
    format!("{branch}{SEPARATOR}{project}.{previews_domain}")
}

pub fn production_host(project: &ProjectSlug, platform_domain: &str) -> String {
    format!("{project}.{platform_domain}")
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
    /// The app whose process serves the name, and so where it is placed: the revision's own environment. A
    /// build of the production branch is production's at its preview name too (one process, decision 0051),
    /// wherever previews are placed.
    pub runs_as: EnvTarget,
}

/// The names `project` answers on Weft's domains: on the platform domain the build production serves, while
/// it serves one, and on the previews domain the newest ready build of each branch (`revisions` newest
/// first). Branches whose names make the same label share it, and the newest build of any of them has it.
pub fn app_names(
    project: &ProjectSlug,
    production: Option<&RevisionId>,
    revisions: &[Revision],
    domains: OurDomains<'_>,
) -> Vec<AppName> {
    let live = production.map(|revision| AppName {
        host: production_host(project, domains.platform),
        environment: EnvTarget::Production,
        revision: revision.clone(),
        runs_as: EnvTarget::Production,
    });
    let mut seen = std::collections::BTreeSet::new();
    let previews = revisions.iter().filter(|r| r.status == RevisionStatus::Ready).filter_map(|revision| {
        let label = BranchLabel::from_branch(&revision.branch);
        seen.insert(label.clone()).then(|| AppName {
            host: preview_host(&label, project, domains.previews),
            environment: EnvTarget::Preview,
            revision: revision.id.clone(),
            runs_as: revision.environment,
        })
    });
    live.into_iter().chain(previews).collect()
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;

    fn project(name: &str) -> ProjectSlug {
        ProjectSlug::parse(name).unwrap()
    }

    #[test]
    fn builds_a_preview_host_inside_one_dns_label() {
        let host = preview_host(&BranchLabel::from_branch("feature/login"), &project("shop"), "weft.page");
        assert_eq!(host, "feature-login--shop.weft.page");
    }

    #[test]
    fn reads_a_preview_host_back() {
        let label = PreviewLabel::from_host("Feature-Login--Shop.weft.page.", "weft.page").unwrap();
        assert_eq!(label.branch.as_str(), "feature-login");
        assert_eq!(label.project.as_str(), "shop");
    }

    #[test]
    fn refuses_hosts_that_are_not_previews() {
        assert_eq!(PreviewLabel::from_host("shop.weft.app", "weft.page"), None);
        assert_eq!(PreviewLabel::from_host("a.b--shop.weft.page", "weft.page"), None);
        assert_eq!(PreviewLabel::from_host("weft.page", "weft.page"), None);
        assert_eq!(PreviewLabel::from_host("noseparator.weft.page", "weft.page"), None);
        assert_eq!(PreviewLabel::from_host("evilweft.page", "weft.page"), None);
    }

    fn built(id: &str, branch: &str, status: RevisionStatus) -> Revision {
        Revision {
            id: RevisionId::parse(id).unwrap(),
            project: crate::ids::ProjectId::parse("prj_1").unwrap(),
            branch: branch.to_owned(),
            environment: crate::env::EnvTarget::for_branch(branch, "main"),
            commit: None,
            status,
            failure: None,
            warnings: Vec::new(),
            running: None,
            smoke: None,
            github: None,
            created_at: crate::time::Timestamp::from_millis(0),
        }
    }

    const OURS: OurDomains<'static> = OurDomains { platform: "weft.app", previews: "weft.page" };

    fn hosts(names: &[AppName]) -> Vec<(&str, EnvTarget, &str, EnvTarget)> {
        names.iter().map(|n| (n.host.as_str(), n.environment, n.revision.as_str(), n.runs_as)).collect()
    }

    #[test]
    fn names_production_while_it_serves_a_build_and_each_branchs_newest_ready_build() {
        // Newest first, as the store lists them.
        let revisions = [
            built("rev_5", "feature/login", RevisionStatus::Building),
            built("rev_4", "feature/login", RevisionStatus::Ready),
            built("rev_3", "Feature_Login", RevisionStatus::Ready),
            built("rev_2", "main", RevisionStatus::Failed),
            built("rev_1", "main", RevisionStatus::Ready),
        ];
        let live = RevisionId::parse("rev_1").unwrap();
        assert_eq!(
            hosts(&app_names(&project("shop"), Some(&live), &revisions, OURS)),
            [
                ("shop.weft.app", EnvTarget::Production, "rev_1", EnvTarget::Production),
                ("feature-login--shop.weft.page", EnvTarget::Preview, "rev_4", EnvTarget::Preview),
                // Production's build at its branch's preview name: production's process serves it.
                ("main--shop.weft.page", EnvTarget::Preview, "rev_1", EnvTarget::Production),
            ]
        );
        let unlaunched = app_names(&project("shop"), None, &revisions[..1], OURS);
        assert!(unlaunched.is_empty(), "nothing live and nothing ready: no names");
    }

    proptest! {
        #[test]
        fn preview_hosts_round_trip(branch in ".{0,80}", name in "[a-z]([a-z0-9]|-[a-z0-9]){0,14}") {
            let (branch, project) = (BranchLabel::from_branch(&branch), project(&name));
            let host = preview_host(&branch, &project, "previews.example");
            let label = host.split('.').next().unwrap();
            prop_assert!(label.len() <= 63);
            let parsed = PreviewLabel::from_host(&host, "previews.example").unwrap();
            prop_assert_eq!(parsed, PreviewLabel { branch, project });
        }
    }
}
