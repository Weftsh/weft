//! The work a claim hands an agent: a build of a revision, built ahead or not, or a one-off command against one.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use weft_domain::{Job, JobKind, RepoToken};

/// `Debug` shows a build's variables by name alone: their values are secrets.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Work {
    Build {
        project: String,
        revision: String,
        /// `owner/name` on GitHub.
        repo: String,
        branch: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        commit: Option<String>,
        /// The project's variables for the environment this branch builds in, for the build and the app.
        #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
        env: BTreeMap<String, String>,
        /// Where in the repository the project lives (`web/site`); the root when absent.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        root: Option<String>,
        /// Whether this is the production branch's build, which starts as many replicas as production runs.
        #[serde(default)]
        production: bool,
        /// Started by a push, so the project's own rules (vercel.json's `git.deploymentEnabled` and
        /// `ignoreCommand`) may skip it (decision 0068). A deploy someone asked for, and a rebuild, build whatever
        /// they say.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        pushed: bool,
        /// What a private repository is read with: a token GitHub gave for this repository alone, for an hour,
        /// through the team's installation of Weft's GitHub App (decision 0045). Absent, it is cloned as anyone
        /// would. `Debug` never shows it.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        token: Option<Box<RepoToken>>,
        /// For a rebuild, the runtime the revision's first build ran on, which it is built on again (decision 0090).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        toolchain: Option<Box<weft_domain::Toolchain>>,
        /// A prebuild (decision 0094): build it and keep it in the team's bucket before reporting, for the server its
        /// app runs on to take; run nothing of it. Handed only to an agent that says it builds ahead.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        ahead: bool,
        /// A rebuild (decision 0036): a revision built before, built or taken again on a server that lacks it. A
        /// preview it takes from the team's bucket is not smoke-tested again.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        again: bool,
        /// A deploy a build server built ahead, its release command run there (decision 0094): one that must be built
        /// after all, as when the bucket cannot be read, does not run it again.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        built_ahead: bool,
        /// A deploy from a folder (decision 0096): fetch this archive and unpack it in place of a clone; it has no
        /// commit. Absent, the repository is cloned.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        upload: Option<Box<crate::uploads::FolderArchive>>,
        /// The project's own build settings as they are when the build is handed out (decision 0098), which fill
        /// what its configuration leaves unset.
        #[serde(default, skip_serializing_if = "weft_domain::ProjectBuild::is_empty")]
        build: Box<weft_domain::ProjectBuild>,
        /// Whether a Dockerfile build's one process is a worker with no HTTP PORT (decision 0206). Absent or
        /// false from a control plane from before it: one web process, as decision 0077.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        worker_only: bool,
        /// Where the deploy is reached, which its build and its app are told as Vercel tells them (decision 0139).
        /// Absent from a control plane from before it: the build and the app go without those variables.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        urls: Option<Box<weft_domain::DeployUrls>>,
        /// The commit of the branch's last deploy that went live, which the project's `ignoreCommand` is told as
        /// `VERCEL_GIT_PREVIOUS_SHA` (decision 0139).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        previous: Option<String>,
        /// What GitHub said of the deploy's commit (decision 0142), which its build, its `ignoreCommand` and its app
        /// are told as Vercel tells them. Absent for a deploy GitHub said nothing of, and from a control plane from
        /// before it.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        github: Option<Box<weft_domain::GitHubIds>>,
        /// The team's projects its deploy file may name among its related projects (decision 0167), and where each is
        /// reached now; which it names is the file's to say, read on the server. Absent from a control plane from
        /// before it: the build and the app are told nothing of them.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        related: Option<Vec<weft_domain::RelatedProject>>,
    },
    /// A command to run once against a deployment this server has the build of (decision 0083), in a copy of the
    /// build, with the variables the server kept for it when it was built. Handed only to an agent that says it
    /// takes runs.
    Run { project: String, revision: String, command: String },
    /// Work of a kind this release does not know, from a newer control plane: reported failed at once, saying so, where
    /// an answer nobody could read would leave the job waiting out its lease each time it is handed out.
    #[serde(other)]
    Unknown,
}

impl std::fmt::Debug for Work {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Build {
                project, revision, repo, branch, commit, env, production, ahead, again, ..
            } => f
                .debug_struct("Build")
                .field("project", project)
                .field("revision", revision)
                .field("repo", repo)
                .field("branch", branch)
                .field("commit", commit)
                .field("env", &env.keys().collect::<Vec<_>>())
                .field("production", production)
                .field("ahead", ahead)
                .field("again", again)
                .finish_non_exhaustive(),
            Self::Run { project, revision, command } => f
                .debug_struct("Run")
                .field("project", project)
                .field("revision", revision)
                .field("command", command)
                .finish(),
            Self::Unknown => f.write_str("Unknown"),
        }
    }
}

/// A job handed to an agent. Renew well inside `lease_seconds`, or another server may take it over.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AssignedJob {
    pub id: String,
    pub work: Work,
    pub lease_seconds: u64,
}

impl AssignedJob {
    pub fn of(job: &Job, lease_seconds: u64, env: BTreeMap<String, String>) -> Self {
        let work = match &job.kind {
            JobKind::Build {
                project,
                revision,
                repo,
                branch,
                environment,
                commit,
                root,
                pushed,
                again,
                ahead,
            } => Work::Build {
                project: project.to_string(),
                revision: revision.to_string(),
                repo: repo.to_string(),
                branch: branch.clone(),
                commit: commit.clone(),
                env,
                root: root.as_ref().map(ToString::to_string),
                production: *environment == weft_domain::EnvTarget::Production,
                pushed: *pushed && again.is_none(),
                token: None,
                toolchain: None,
                ahead: *ahead,
                again: again.is_some(),
                built_ahead: false,
                upload: None,
                build: Box::default(),
                worker_only: false,
                urls: None,
                previous: None,
                github: None,
                related: None,
            },
            JobKind::Run { project, revision, command, .. } => Work::Run {
                project: project.to_string(),
                revision: revision.to_string(),
                command: command.to_string(),
            },
        };
        Self { id: job.id.to_string(), work, lease_seconds }
    }

    /// The job, built on `ran` (a rebuild's first build's runtime), when it is a build.
    #[must_use]
    pub fn on_toolchain(mut self, ran: Option<weft_domain::Toolchain>) -> Self {
        if let Work::Build { toolchain, .. } = &mut self.work {
            *toolchain = ran.map(Box::new);
        }
        self
    }

    /// The job, saying whether a build server built its deploy ahead already.
    #[must_use]
    pub fn after_a_prebuild(mut self, done: bool) -> Self {
        if let Work::Build { built_ahead, .. } = &mut self.work {
            *built_ahead = done;
        }
        self
    }

    /// The job, of the folder `archive` holds when it is a deploy from one.
    #[must_use]
    pub fn of_folder(mut self, archive: Option<crate::uploads::FolderArchive>) -> Self {
        if let Work::Build { upload, .. } = &mut self.work {
            *upload = archive.map(Box::new);
        }
        self
    }

    /// The job, built with its project's own `settings` when it is a build.
    #[must_use]
    pub fn with_build(mut self, settings: weft_domain::ProjectBuild) -> Self {
        if let Work::Build { build, .. } = &mut self.work {
            **build = settings;
        }
        self
    }

    /// The job, with whether a Dockerfile build runs as a worker only (decision 0206).
    #[must_use]
    pub fn with_worker_only(mut self, enabled: bool) -> Self {
        if let Work::Build { worker_only, .. } = &mut self.work {
            *worker_only = enabled;
        }
        self
    }

    /// The job, with where its deploy is reached and the commit its branch last went live with, when it is a build.
    #[must_use]
    pub fn reached_at(mut self, reached: Option<weft_domain::DeployUrls>, last: Option<String>) -> Self {
        if let Work::Build { urls, previous, .. } = &mut self.work {
            *urls = reached.map(Box::new);
            *previous = last;
        }
        self
    }

    /// The job, with what GitHub said of its commit, when it is a build.
    #[must_use]
    pub fn with_github(mut self, said: Option<weft_domain::GitHubIds>) -> Self {
        if let Work::Build { github, .. } = &mut self.work {
            *github = said.map(Box::new);
        }
        self
    }

    /// The job, with the projects its deploy file may name as related, when it is a build.
    #[must_use]
    pub fn with_related(mut self, known: Vec<weft_domain::RelatedProject>) -> Self {
        if let Work::Build { related, .. } = &mut self.work {
            *related = Some(known);
        }
        self
    }

    /// The job, with the token its repository is read with.
    #[must_use]
    pub fn with_token(mut self, given: Option<RepoToken>) -> Self {
        if let Work::Build { token, .. } = &mut self.work {
            *token = given.map(Box::new);
        }
        self
    }
}

#[cfg(test)]
mod tests {
    use weft_domain::{JobId, Lease, ProjectId, RepoRef, RevisionId, Timestamp};

    use super::*;

    fn job() -> Job {
        let kind = JobKind::Build {
            project: ProjectId::parse("prj_secret").unwrap(),
            revision: RevisionId::parse("rev_1").unwrap(),
            repo: RepoRef::parse("acme/secret").unwrap(),
            branch: "main".to_owned(),
            environment: weft_domain::EnvTarget::Production,
            commit: None,
            root: None,
            pushed: false,
            again: None,
            ahead: false,
        };
        Job {
            id: JobId::parse("job_1").unwrap(),
            kind,
            lease: Lease::new(3, 10),
            created_at: Timestamp::from_millis(0),
        }
    }

    #[test]
    fn a_jobs_token_goes_to_the_server_and_never_into_debug() {
        let token = RepoToken::new("ghs_reads-acme-secret", Timestamp::from_millis(1_796_295_600_000));
        let assigned = AssignedJob::of(&job(), 60, BTreeMap::new()).with_token(Some(token));
        let wire = serde_json::to_value(&assigned).unwrap();
        assert_eq!(
            wire["work"]["token"],
            serde_json::json!({ "token": "ghs_reads-acme-secret", "expires_at": 1_796_295_600_000_u64 })
        );
        assert_eq!(serde_json::from_value::<AssignedJob>(wire).unwrap(), assigned);
        assert!(!format!("{assigned:?}").contains("ghs_"), "{assigned:?}");
        let anonymous = serde_json::to_value(AssignedJob::of(&job(), 60, BTreeMap::new())).unwrap();
        assert!(anonymous["work"].get("token").is_none(), "{anonymous}");
    }

    #[test]
    fn a_build_says_where_it_is_reached_and_an_older_claim_reads_as_none() {
        let urls = weft_domain::DeployUrls {
            branch: "main--secret.preview.weft.app".to_owned(),
            production: "secret.example".to_owned(),
        };
        let assigned =
            AssignedJob::of(&job(), 60, BTreeMap::new()).reached_at(Some(urls), Some("abc123".to_owned()));
        let wire = serde_json::to_value(&assigned).unwrap();
        assert_eq!(
            wire["work"]["urls"],
            serde_json::json!({ "branch": "main--secret.preview.weft.app", "production": "secret.example" })
        );
        assert_eq!(wire["work"]["previous"], "abc123");
        assert_eq!(serde_json::from_value::<AssignedJob>(wire).unwrap(), assigned);
        let older = serde_json::to_value(AssignedJob::of(&job(), 60, BTreeMap::new())).unwrap();
        assert!(older["work"].get("urls").is_none() && older["work"].get("previous").is_none(), "{older}");
        let Work::Build { urls, previous, .. } = serde_json::from_value::<AssignedJob>(older).unwrap().work
        else {
            unreachable!()
        };
        assert_eq!((urls, previous), (None, None));
    }

    #[test]
    fn a_build_says_what_github_said_of_it_and_an_older_claim_reads_as_none() {
        let said = weft_domain::GitHubIds::new(Some(117_716_146), Some("ada"), None);
        let assigned = AssignedJob::of(&job(), 60, BTreeMap::new()).with_github(Some(said));
        let wire = serde_json::to_value(&assigned).unwrap();
        assert_eq!(wire["work"]["github"], serde_json::json!({ "repo": 117_716_146_u64, "author": "ada" }));
        assert_eq!(serde_json::from_value::<AssignedJob>(wire).unwrap(), assigned);
        let older = serde_json::to_value(AssignedJob::of(&job(), 60, BTreeMap::new())).unwrap();
        assert!(older["work"].get("github").is_none(), "{older}");
        let Work::Build { github, .. } = serde_json::from_value::<AssignedJob>(older).unwrap().work else {
            unreachable!()
        };
        assert_eq!(github, None);
    }

    #[test]
    fn a_prebuild_says_it_is_built_ahead_and_an_older_agent_reads_none() {
        let ahead = Job { kind: job().kind.ahead().unwrap(), ..job() };
        let wire = serde_json::to_value(AssignedJob::of(&ahead, 60, BTreeMap::new())).unwrap();
        assert_eq!(wire["work"]["ahead"], true);
        let deploy = serde_json::to_value(AssignedJob::of(&job(), 60, BTreeMap::new())).unwrap();
        assert!(deploy["work"].get("ahead").is_none(), "{deploy}");
    }

    #[test]
    fn a_deploy_a_build_server_built_says_so_and_an_older_agent_reads_none() {
        let after = |done| AssignedJob::of(&job(), 60, BTreeMap::new()).after_a_prebuild(done);
        assert_eq!(serde_json::to_value(after(true)).unwrap()["work"]["built_ahead"], true);
        let deploy = serde_json::to_value(after(false)).unwrap();
        assert!(deploy["work"].get("built_ahead").is_none(), "{deploy}");
    }

    #[test]
    fn a_rebuild_says_so_and_a_deploy_does_not() {
        let again = weft_domain::Rebuild {
            server: weft_domain::ServerId::parse("srv_2").unwrap(),
            folder: "f".to_owned(),
            round: 1,
        };
        let JobKind::Build {
            project, revision, repo, branch, environment, commit, root, pushed, ahead, ..
        } = job().kind
        else {
            unreachable!()
        };
        let kind = JobKind::Build {
            project,
            revision,
            repo,
            branch,
            environment,
            commit,
            root,
            pushed,
            ahead,
            again: Some(again),
        };
        let rebuild =
            serde_json::to_value(AssignedJob::of(&Job { kind, ..job() }, 60, BTreeMap::new())).unwrap();
        assert_eq!(rebuild["work"]["again"], true);
        let deploy = serde_json::to_value(AssignedJob::of(&job(), 60, BTreeMap::new())).unwrap();
        assert!(deploy["work"].get("again").is_none(), "{deploy}");
    }
}
