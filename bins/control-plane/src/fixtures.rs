//! Values the control plane's own tests build from. They live outside `http/`, whose every change starts the
//! dashboard's gate, so that a field added to a domain type lands in a push of its own (CLAUDE.md, "Known fixes").

use std::sync::Arc;

use weft_adapter_fakes::{FakeBuckets, MemoryStore};
use weft_domain::kept::KeptObject;
use weft_domain::{
    AccessPolicy, BucketPlace, Project, ProjectId, ProjectSlug, RepoRef, RevisionId, TeamId, Timestamp,
};
use weft_ports::{ObjectStore, ProjectStore};

use crate::state::{AppState, InMemory};

/// `team_a`'s project `name` (`prj_<name>`), built from `acme/<name>`, with everything else as a new project has it.
pub(crate) fn project(name: &str) -> Project {
    Project {
        id: ProjectId::parse(&format!("prj_{name}")).unwrap(),
        team: TeamId::parse("team_a").unwrap(),
        name: ProjectSlug::parse(name).unwrap(),
        repo: RepoRef::parse(&format!("acme/{name}")).unwrap(),
        root: None,
        access: AccessPolicy::default(),
        freeze: weft_domain::FreezePolicy::default(),
        memory: weft_domain::MemoryFigures::default(),
        firewall: weft_domain::Firewall::default(),
        production_branch: "main".to_owned(),
        branch_previews_enabled: true,
        auto_deploy: true,
        deploy_paths: Default::default(),
        worker_only: false,
        uptime_alerts_enabled: true,
        uptime_recovery_alerts: true,
        downtime_alert_delay_seconds: None,
        pause_alerts_during_deploy: None,
        imported_from: None,
        stopped: None,
        stops: 0,
        build: Default::default(),
        created_at: Timestamp::from_millis(0),
    }
}

/// `project` stopped by its team, as one that was made stopped: no port writes a stop yet (#1832).
pub(crate) async fn stop(state: &AppState<InMemory>, project: &Project) {
    let running = state.projects.forget_project(&project.team, &project.name).unwrap();
    let stopped = weft_testkit::stopped_project().stopped;
    state.projects.create(Project { stopped, ..running }).await.unwrap();
}

/// `team`'s bucket, connected and in memory: `state` opens its buckets from `buckets`.
pub(crate) async fn bucket_of(
    state: &AppState<InMemory>,
    buckets: &FakeBuckets,
    team: &TeamId,
) -> Arc<MemoryStore> {
    // A bucket's name holds no `_`.
    let name = team.as_str().replace('_', "-");
    let store = buckets.make(&name, "AKIAACME", "s3cr3t");
    let place = BucketPlace::parse("https://s3.example", "auto", &name, None).unwrap();
    state.storage(team).connect(buckets, place, "AKIAACME", "s3cr3t").await.unwrap();
    store
}

/// `bucket` holds the build of `project`'s `revision`.
pub(crate) async fn keeps(bucket: &MemoryStore, project: &ProjectId, revision: &str) {
    let revision = RevisionId::parse(revision).unwrap();
    let build = KeptObject::Build { project: project.clone(), revision };
    bucket.put(&build.key(), b"a build".to_vec()).await.unwrap();
}
