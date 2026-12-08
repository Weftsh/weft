//! The variables Vercel gives a deployment (decisions 0068, 0138, 0139): its build sees them with `CI`, its running
//! app without, and Weft gives both what it has of each. Frameworks made for Vercel read them: SvelteKit's
//! `adapter-auto` picks Vercel's adapter by `VERCEL`, Next.js takes a page's `metadataBase` from the URLs, and an
//! app's own code asks `VERCEL_ENV` whether it is production.

use serde::{Deserialize, Serialize};

use crate::alias::RevisionStatus;
use crate::custom_domain::CustomDomain;
use crate::hostname::{OurDomains, preview_host, production_host};
use crate::ids::RevisionId;
use crate::names::{BranchLabel, ProjectSlug};
use crate::project::RepoRef;
use crate::revision::Revision;

/// Where a deployment is reached, as Vercel's variables name it: host names, with no scheme.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeployUrls {
    /// The branch's own address, which serves the branch's newest deploy: `VERCEL_BRANCH_URL`, and `VERCEL_URL`
    /// too, since Weft gives no address to one deployment alone.
    pub branch: String,
    /// Production's address, `VERCEL_PROJECT_PRODUCTION_URL`: the shortest of the project's custom domains, as Vercel
    /// picks it, or else its name on the platform's domain.
    pub production: String,
}

impl DeployUrls {
    /// The addresses of a deploy of `branch` of `project`, which has `domains` of its own.
    pub fn of(project: &ProjectSlug, branch: &str, domains: &[CustomDomain], ours: OurDomains<'_>) -> Self {
        let shortest = domains
            .iter()
            .map(CustomDomain::as_str)
            .min_by(|a, b| a.len().cmp(&b.len()).then_with(|| a.cmp(b)));
        Self {
            branch: preview_host(&BranchLabel::from_branch(branch), project, ours.previews),
            production: shortest.map_or_else(|| production_host(project, ours.platform), ToOwned::to_owned),
        }
    }
}

/// The commit `branch` last went live with, before `this` deploy (`VERCEL_GIT_PREVIOUS_SHA`, which Vercel gives the
/// Ignored Build Step alone): the newest of its ready deploys that has a commit.
pub fn previous_commit(revisions: &[Revision], branch: &str, this: &RevisionId) -> Option<String> {
    revisions
        .iter()
        .filter(|r| r.branch == branch && r.id != *this && r.status == RevisionStatus::Ready)
        .filter_map(|r| Some((r.created_at, r.commit.as_ref()?)))
        .max_by_key(|(at, _)| *at)
        .map(|(_, commit)| commit.clone())
}

/// A deployment as Vercel's variables describe it.
#[derive(Debug, Clone, Copy)]
pub struct VercelEnv<'a> {
    /// Production's deploy, or a preview's.
    pub production: bool,
    /// The project's id (`VERCEL_PROJECT_ID`).
    pub project: &'a str,
    /// The revision's id (`VERCEL_DEPLOYMENT_ID`).
    pub deployment: &'a str,
    pub repo: &'a RepoRef,
    pub branch: &'a str,
    /// The commit built: none for a deploy from a folder.
    pub commit: Option<&'a str>,
    /// Where it is reached: none from a control plane from before decision 0139.
    pub urls: Option<&'a DeployUrls>,
}

impl VercelEnv<'_> {
    /// What the running app sees: every variable a build sees but `CI`, which Vercel gives builds alone.
    /// `VERCEL_REGION` is left out: Weft has no regions, and an app that reads it finds it unset, as under
    /// `next start`.
    pub fn run(&self) -> Vec<(String, String)> {
        let environment = if self.production { "production" } else { "preview" };
        let mut vars = vec![
            ("VERCEL", "1".to_owned()),
            ("VERCEL_ENV", environment.to_owned()),
            ("VERCEL_TARGET_ENV", environment.to_owned()),
            ("VERCEL_PROJECT_ID", self.project.to_owned()),
            ("VERCEL_DEPLOYMENT_ID", self.deployment.to_owned()),
            ("VERCEL_GIT_PROVIDER", "github".to_owned()),
            ("VERCEL_GIT_REPO_OWNER", self.repo.owner().to_owned()),
            ("VERCEL_GIT_REPO_SLUG", self.repo.name().to_owned()),
            ("VERCEL_GIT_COMMIT_REF", self.branch.to_owned()),
        ];
        if let Some(commit) = self.commit {
            vars.push(("VERCEL_GIT_COMMIT_SHA", commit.to_owned()));
        }
        if let Some(urls) = self.urls {
            vars.push(("VERCEL_URL", urls.branch.clone()));
            vars.push(("VERCEL_BRANCH_URL", urls.branch.clone()));
            vars.push(("VERCEL_PROJECT_PRODUCTION_URL", urls.production.clone()));
        }
        vars.into_iter().map(|(key, value)| (key.to_owned(), value)).collect()
    }

    /// What a build sees: the running app's variables, and `CI=1`.
    pub fn build(&self) -> Vec<(String, String)> {
        let mut vars = self.run();
        vars.insert(1, ("CI".to_owned(), "1".to_owned()));
        vars
    }
}

#[cfg(test)]
#[path = "vercel_env_tests.rs"]
mod tests;
