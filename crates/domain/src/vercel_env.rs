//! The variables Vercel gives a deployment (decisions 0068, 0138, 0139, 0141, 0142): its build sees them with `CI`, its running
//! app without, and Weft gives both what it has of each. Frameworks made for Vercel read them: SvelteKit's
//! `adapter-auto` picks Vercel's adapter by `VERCEL`, Next.js takes a page's `metadataBase` from the URLs, and an
//! app's own code asks `VERCEL_ENV` whether it is production.

use serde::{Deserialize, Serialize};

use crate::alias::RevisionStatus;
use crate::commit_note::CommitNote;
use crate::custom_domain::CustomDomain;
use crate::github_ids::GitHubIds;
use crate::hostname::{OurDomains, preview_host, production_host};
use crate::ids::RevisionId;
use crate::names::{BranchLabel, ProjectSlug};
use crate::project::RepoRef;
use crate::revision::Revision;

/// Where a deployment is reached, as Vercel's variables name it: host names, with no scheme.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeployUrls {
    /// The branch's own address, which serves the branch's newest deploy: `VERCEL_BRANCH_URL`, and `VERCEL_URL`
    /// too, since Weft gives no address to one deployment alone. Production's address for its build of a promoted
    /// preview, which its branch's never serves (decision 0248).
    pub branch: String,
    /// Production's address, `VERCEL_PROJECT_PRODUCTION_URL`: the shortest of the project's custom domains, as Vercel
    /// picks it, or else its name on the platform's domain.
    pub production: String,
}

impl DeployUrls {
    /// The addresses of a deploy of `branch` of `project`, which has `domains` of its own.
    pub fn of(
        project: &ProjectSlug,
        id: &crate::ids::ProjectId,
        branch: &str,
        domains: &[CustomDomain],
        ours: OurDomains<'_>,
    ) -> Self {
        let scope = crate::names::project_scope(id);
        let shortest = domains
            .iter()
            .map(CustomDomain::as_str)
            .min_by(|a, b| a.len().cmp(&b.len()).then_with(|| a.cmp(b)));
        Self {
            branch: preview_host(&BranchLabel::from_branch(branch), project, &scope, ours.previews),
            production: shortest
                .map_or_else(|| production_host(project, &scope, ours.platform), ToOwned::to_owned),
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
    /// What that commit says of itself: none for a folder, or where its source could not say (decision 0141).
    pub note: Option<&'a CommitNote>,
    /// What GitHub said of it (decision 0142): none for a deploy GitHub said nothing of.
    pub github: Option<&'a GitHubIds>,
    /// Where it is reached: none from a control plane from before decision 0139.
    pub urls: Option<&'a DeployUrls>,
    /// Where the projects its deploy file names as related are reached (`VERCEL_RELATED_PROJECTS`, decision 0167): none
    /// where it names none.
    pub related: Option<&'a str>,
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
        if let Some(note) = self.note {
            vars.push(("VERCEL_GIT_COMMIT_MESSAGE", note.message().to_owned()));
            vars.push(("VERCEL_GIT_COMMIT_AUTHOR_NAME", note.author().to_owned()));
        }
        if let Some(github) = self.github {
            if let Some(repo) = github.repo() {
                vars.push(("VERCEL_GIT_REPO_ID", repo.to_string()));
            }
            if let Some(login) = github.author() {
                vars.push(("VERCEL_GIT_COMMIT_AUTHOR_LOGIN", login.to_owned()));
            }
            // Empty for a branch with no pull request, as Vercel gives it.
            let pull_request = github.pull_request().map_or_else(String::new, |number| number.to_string());
            vars.push(("VERCEL_GIT_PULL_REQUEST_ID", pull_request));
        }
        if let Some(urls) = self.urls {
            vars.push(("VERCEL_URL", urls.branch.clone()));
            vars.push(("VERCEL_BRANCH_URL", urls.branch.clone()));
            vars.push(("VERCEL_PROJECT_PRODUCTION_URL", urls.production.clone()));
        }
        if let Some(related) = self.related {
            vars.push(("VERCEL_RELATED_PROJECTS", related.to_owned()));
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

/// The prefix under which a framework's builds see Vercel's variables, from `framework` (`vercel.json`'s id, or
/// detection's), as Vercel's own list of frameworks names it (decision 0140): what its client code may read, since
/// each inlines only variables named so. Weft builds every SvelteKit as Kit 1 and later, Vercel's `sveltekit-1`,
/// which has none; Vercel's `sveltekit`, Kit before 1, has `VITE_`. Weft's `hydrogen` is Hydrogen 2, which Vercel finds
/// as Remix and gives none; Vercel's own `hydrogen`, with `PUBLIC_`, is Hydrogen 1's preset (decision 0143).
pub fn env_prefix(framework: &str) -> Option<&'static str> {
    Some(match framework {
        "nextjs" | "blitzjs" => "NEXT_PUBLIC_",
        "nuxtjs" => "NUXT_ENV_",
        "astro" => "PUBLIC_",
        "gatsby" => "GATSBY_",
        "create-react-app" => "REACT_APP_",
        "vite" | "solidstart" | "solidstart-1" => "VITE_",
        "vue" => "VUE_APP_",
        "redwoodjs" => "REDWOOD_ENV_",
        "sanity" | "sanity-v2" => "SANITY_STUDIO_",
        _ => return None,
    })
}

/// The variables of a deploy that Vercel copies under a framework's prefix: these, and every `VERCEL_GIT_` one.
const COPIED: [&str; 8] = [
    "VERCEL_URL",
    "VERCEL_ENV",
    "VERCEL_TARGET_ENV",
    "VERCEL_REGION",
    "VERCEL_BRANCH_URL",
    "VERCEL_PROJECT_PRODUCTION_URL",
    "VERCEL_DEPLOYMENT_ID",
    "VERCEL_PROJECT_ID",
];

/// What Vercel's builders add to a build's variables `env` for a framework with `prefix` (`getPrefixedEnvVars` in
/// `@vercel/build-utils`, decision 0140): a copy of each of [`COPIED`] and the `VERCEL_GIT_` ones under the prefix,
/// none over a variable `env` already has, and `TURBO_CI_VENDOR_ENV_KEY`, which tells Turborepo to leave those
/// copies out of its cache's hash. Nothing where `env` has no `VERCEL_URL`, as there.
pub fn prefixed(prefix: &str, env: &[(String, String)]) -> Vec<(String, String)> {
    if !env.iter().any(|(key, _)| key == "VERCEL_URL") {
        return Vec::new();
    }
    let mut copies: Vec<(String, String)> = env
        .iter()
        .filter(|(key, _)| COPIED.contains(&key.as_str()) || key.starts_with("VERCEL_GIT_"))
        .map(|(key, value)| (format!("{prefix}{key}"), value.clone()))
        .filter(|(copy, _)| !env.iter().any(|(key, _)| key == copy))
        .collect();
    copies.push(("TURBO_CI_VENDOR_ENV_KEY".to_owned(), format!("{prefix}VERCEL_")));
    copies
}

#[cfg(test)]
#[path = "vercel_env_tests.rs"]
mod tests;
