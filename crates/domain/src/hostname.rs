//! The hostnames apps are served on, and reading them back at the router.
//!
//! Production: `<project>.<platform-domain>`. Preview: `<branch>--<project>.<previews-domain>`, one DNS
//! label, so a single wildcard certificate covers every preview.

use crate::names::{BranchLabel, ProjectSlug, SEPARATOR};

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
        Some(Self {
            branch: BranchLabel::parse_label(branch)?,
            project: ProjectSlug::parse(project).ok()?,
        })
    }

    /// Reads a full hostname under `previews_domain`, ignoring case and a trailing dot.
    pub fn from_host(host: &str, previews_domain: &str) -> Option<Self> {
        let host = host.trim_end_matches('.').to_ascii_lowercase();
        let label = host
            .strip_suffix(&previews_domain.to_ascii_lowercase())?
            .strip_suffix('.')?;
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

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;

    fn project(name: &str) -> ProjectSlug {
        ProjectSlug::parse(name).unwrap()
    }

    #[test]
    fn builds_a_preview_host_inside_one_dns_label() {
        let host = preview_host(
            &BranchLabel::from_branch("feature/login"),
            &project("shop"),
            "weft.page",
        );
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
        assert_eq!(
            PreviewLabel::from_host("noseparator.weft.page", "weft.page"),
            None
        );
        assert_eq!(PreviewLabel::from_host("evilweft.page", "weft.page"), None);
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
