use std::sync::Arc;
use std::time::Duration;

use weft_adapter_fakes::{
    ManualClock, MemoryDeployments, MemoryJobs, MemoryProjects, MemoryServers, MemoryStore, MemoryUploads,
    SequentialIds,
};
use weft_domain::{JobKind, ProjectSlug, RepoRef, Timestamp};
use weft_ports::{DeploymentStore, JobQueue, StoreOperation};
use weft_testkit::block_on;

use super::*;
use crate::builds::BuildPolicy;
use crate::free_gate::Unbilled;

const DIGEST: &str = "9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08";
const NO_BUCKET: Option<&Arc<MemoryStore>> = None;

struct World {
    uploads: MemoryUploads,
    jobs: MemoryJobs,
    deployments: MemoryDeployments,
    servers: MemoryServers,
    ids: SequentialIds,
    clock: ManualClock,
    bucket: Arc<MemoryStore>,
}

fn project(id: &str) -> Project {
    Project {
        id: ProjectId::parse(id).unwrap(),
        team: TeamId::first(),
        name: ProjectSlug::parse("shop").unwrap(),
        repo: RepoRef::parse("acme/shop").unwrap(),
        root: None,
        access: weft_domain::AccessPolicy::default(),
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

fn shop() -> Project {
    project("prj_shop")
}

impl World {
    fn new() -> Self {
        Self {
            uploads: MemoryUploads::default(),
            jobs: MemoryJobs::default(),
            deployments: MemoryDeployments::default(),
            servers: MemoryServers::default(),
            ids: SequentialIds::default(),
            clock: ManualClock::at(1_000_000),
            bucket: Arc::new(MemoryStore::default()),
        }
    }

    fn uploads(&self) -> Uploads<'_, MemoryUploads, SequentialIds, ManualClock> {
        Uploads { store: &self.uploads, ids: &self.ids, clock: &self.clock }
    }

    fn builds(
        &self,
    ) -> Builds<'_, MemoryJobs, MemoryDeployments, MemoryServers, SequentialIds, ManualClock, Unbilled> {
        Builds {
            jobs: &self.jobs,
            deployments: &self.deployments,
            servers: &self.servers,
            ids: &self.ids,
            clock: &self.clock,
            policy: BuildPolicy::default(),
            gate: Unbilled,
        }
    }

    /// An upload of `abcd` for the shop, to the bucket or, with none, the control plane.
    fn upload(&self, bucket: bool) -> (Upload, SendTo) {
        let bucket = bucket.then_some(&self.bucket);
        block_on(self.uploads().create(&shop(), 4, DIGEST, bucket)).unwrap()
    }

    fn receive(&self, upload: &Upload, archive: &[u8], digest: &str) -> Result<Upload, UploadsError> {
        block_on(self.uploads().receive(&upload.team, &upload.id, archive.to_vec(), digest))
    }

    fn deploy(&self, project: &Project, upload: &Upload) -> Result<(Revision, Job), UploadsError> {
        block_on(self.builds().deploy_upload(
            &self.uploads,
            &MemoryProjects::default(),
            project,
            "main",
            &upload.id,
            Some(&self.bucket),
        ))
    }

    fn wait(&self, minutes: u64) {
        self.clock.advance(Duration::from_secs(minutes * 60));
    }

    fn queued(&self) -> usize {
        block_on(self.jobs.waiting(&[shop().id], self.clock.now())).unwrap().len()
    }
}

fn refused(error: UploadsError) -> UploadRefused {
    match error {
        UploadsError::Refused(refused) => refused,
        other => panic!("not a refusal: {other}"),
    }
}

#[test]
fn sends_an_upload_to_the_teams_bucket_by_a_url_signed_for_fifteen_minutes() {
    let world = World::new();
    let (upload, to) = world.upload(true);
    assert_eq!(upload.place, UploadPlace::Bucket);
    let SendTo::Bucket(put) = to else { panic!("not to the bucket") };
    assert!(put.url.contains(&format!("/uploads/prj_shop/{}.tar.gz?", upload.id)), "{}", put.url);
    assert_eq!(put.expires_at.as_millis(), 1_000_000 + 15 * 60 * 1000);
    assert_eq!(world.bucket.answer("PUT", &put.url, b"abcd".to_vec(), world.clock.now()).0, 200);
    let kept = block_on(world.uploads.get(&TeamId::first(), &upload.id)).unwrap();
    assert_eq!(kept, Some(upload), "its record was kept before anything was sent");
}

#[test]
fn sends_an_upload_to_the_control_plane_for_a_team_with_no_bucket() {
    let world = World::new();
    let (upload, to) = block_on(world.uploads().create(&shop(), 4, DIGEST, NO_BUCKET)).unwrap();
    assert_eq!(upload.place, UploadPlace::ControlPlane);
    assert_eq!(to, SendTo::ControlPlane { until: Timestamp::from_millis(1_000_000 + 15 * 60 * 1000) });
    let too_large = block_on(world.uploads().create(&shop(), 101 * 1024 * 1024, DIGEST, NO_BUCKET));
    assert!(matches!(too_large.map_err(refused), Err(UploadRefused::TooLarge(_))));
}

#[test]
fn takes_the_archive_sent_to_the_control_plane_whole_once_and_within_fifteen_minutes() {
    let world = World::new();
    let (upload, _) = world.upload(false);
    let id = upload.id.to_string();
    assert_eq!(
        world.receive(&upload, b"abc", DIGEST).map_err(refused),
        Err(UploadRefused::Mismatch(id.clone()))
    );
    let wrong = "0".repeat(64);
    assert_eq!(
        world.receive(&upload, b"abcd", &wrong).map_err(refused),
        Err(UploadRefused::Mismatch(id.clone()))
    );
    let other = Upload { team: TeamId::parse("team_b").unwrap(), ..upload.clone() };
    assert_eq!(
        world.receive(&other, b"abcd", DIGEST).map_err(refused),
        Err(UploadRefused::NotFound(id.clone()))
    );
    assert!(world.receive(&upload, b"abcd", DIGEST).unwrap().arrived);
    assert_eq!(world.receive(&upload, b"abcd", DIGEST).map_err(refused), Err(UploadRefused::Arrived(id)));
    assert_eq!(block_on(world.uploads().archive(&upload.team, &upload.id)).unwrap(), Some(b"abcd".to_vec()));

    let (late, _) = world.upload(false);
    world.wait(15);
    let late_id = late.id.to_string();
    assert_eq!(world.receive(&late, b"abcd", DIGEST).map_err(refused), Err(UploadRefused::Late(late_id)));
    let (in_bucket, _) = world.upload(true);
    let bucket_id = in_bucket.id.to_string();
    let to_bucket = world.receive(&in_bucket, b"abcd", DIGEST).map_err(refused);
    assert_eq!(to_bucket, Err(UploadRefused::NotFound(bucket_id)), "a bucket's upload never comes here");
}

#[test]
fn deploys_an_upload_once_as_a_deploy_with_no_commit() {
    let world = World::new();
    let (upload, _) = world.upload(false);
    world.receive(&upload, b"abcd", DIGEST).unwrap();
    let (revision, job) = world.deploy(&shop(), &upload).unwrap();
    assert_eq!((revision.commit, revision.github), (None, None), "no commit, so nothing GitHub said of one");
    assert!(
        matches!(&job.kind, JobKind::Build { commit: None, revision: built, .. } if built == &revision.id)
    );
    let marked = block_on(world.uploads.for_revision(&shop().id, &revision.id)).unwrap();
    assert_eq!(marked.map(|u| u.id), Some(upload.id.clone()));
    let again = world.deploy(&shop(), &upload).map_err(refused);
    assert_eq!(again, Err(UploadRefused::Deployed(upload.id.to_string(), revision.id.to_string())));
    assert_eq!(world.queued(), 1, "one upload is one deploy");
}

#[test]
fn deploys_an_upload_only_once_it_is_whole_in_the_bucket() {
    let world = World::new();
    let (upload, to) = world.upload(true);
    let id = upload.id.to_string();
    assert_eq!(world.deploy(&shop(), &upload).map_err(refused), Err(UploadRefused::NotArrived(id.clone())));
    let SendTo::Bucket(put) = to else { panic!("not to the bucket") };
    world.bucket.answer("PUT", &put.url, b"abc".to_vec(), world.clock.now());
    assert_eq!(
        world.deploy(&shop(), &upload).map_err(refused),
        Err(UploadRefused::NotArrived(id)),
        "not its size"
    );
    world.bucket.answer("PUT", &put.url, b"abcd".to_vec(), world.clock.now());
    assert!(world.deploy(&shop(), &upload).is_ok());
}

#[test]
fn refuses_another_projects_upload_and_one_made_over_fifty_minutes_ago() {
    let world = World::new();
    let (upload, _) = world.upload(false);
    world.receive(&upload, b"abcd", DIGEST).unwrap();
    let id = upload.id.to_string();
    let blog = world.deploy(&project("prj_blog"), &upload).map_err(refused);
    assert_eq!(blog, Err(UploadRefused::NotFound(id.clone())));
    world.wait(50);
    assert_eq!(world.deploy(&shop(), &upload).map_err(refused), Err(UploadRefused::Expired(id)));
    assert_eq!(world.queued(), 0);
    let bad_branch = block_on(world.builds().deploy_upload(
        &world.uploads,
        &MemoryProjects::default(),
        &shop(),
        "-x",
        &upload.id,
        NO_BUCKET,
    ));
    assert!(matches!(bad_branch, Err(UploadsError::Build(_))), "a branch git would take for an option");
}

#[test]
fn hands_the_build_a_url_signed_for_an_hour_from_the_bucket_or_the_control_plane() {
    let world = World::new();
    let (upload, to) = world.upload(true);
    let SendTo::Bucket(put) = to else { panic!("not to the bucket") };
    world.bucket.answer("PUT", &put.url, b"abcd".to_vec(), world.clock.now());
    let (revision, _) = world.deploy(&shop(), &upload).unwrap();
    let its = |id: &RevisionId| block_on(world.uploads.for_revision(&shop().id, id)).unwrap();
    let upload = its(&revision.id).unwrap();
    let FetchFrom::Bucket(get) = world.uploads().for_build(&upload, Some(&world.bucket)) else {
        panic!("not from the bucket")
    };
    assert_eq!(get.expires_at.as_millis(), 1_000_000 + 3_600_000);
    assert_eq!(world.bucket.answer("GET", &get.url, Vec::new(), world.clock.now()), (200, b"abcd".to_vec()));
    let let_go = world.uploads().for_build(&upload, NO_BUCKET);
    assert_eq!(let_go, FetchFrom::ControlPlane, "a bucket let go of is no longer reached");

    let (held, _) = world.upload(false);
    world.receive(&held, b"abcd", DIGEST).unwrap();
    let (from_folder, _) = world.deploy(&shop(), &held).unwrap();
    let held = its(&from_folder.id).unwrap();
    assert_eq!(world.uploads().for_build(&held, NO_BUCKET), FetchFrom::ControlPlane);
    let other = block_on(world.builds().deploy(&shop(), "main", Some("a".repeat(40)))).unwrap().0;
    assert_eq!(its(&other.id), None);
}

#[test]
fn removes_an_upload_once_its_build_has_ended_the_bucket_object_first() {
    let world = World::new();
    let (upload, to) = world.upload(true);
    let SendTo::Bucket(put) = to else { panic!("not to the bucket") };
    world.bucket.answer("PUT", &put.url, b"abcd".to_vec(), world.clock.now());
    let (revision, _) = world.deploy(&shop(), &upload).unwrap();
    world.bucket.deny(StoreOperation::Delete);
    let failed = block_on(world.uploads().ended(&shop().id, &revision.id, Some(&world.bucket)));
    assert!(matches!(failed, Err(UploadsError::Bucket(_))));
    assert!(block_on(world.uploads.get(&upload.team, &upload.id)).unwrap().is_some(), "kept, for the sweep");
    world.bucket.allow(StoreOperation::Delete);
    block_on(world.uploads().ended(&shop().id, &revision.id, Some(&world.bucket))).unwrap();
    assert_eq!(block_on(world.bucket.get(&upload.key())).unwrap(), None);
    assert_eq!(block_on(world.uploads.get(&upload.team, &upload.id)).unwrap(), None);
    block_on(world.uploads().ended(&shop().id, &revision.id, Some(&world.bucket))).unwrap();
}

#[test]
fn sweeps_an_upload_nobody_deployed_after_an_hour_and_a_deployed_one_after_a_day() {
    let world = World::new();
    let (undeployed, _) = world.upload(false);
    let (deployed, _) = world.upload(false);
    world.receive(&deployed, b"abcd", DIGEST).unwrap();
    world.deploy(&shop(), &deployed).unwrap();
    world.wait(59);
    assert_eq!(block_on(world.uploads().stale()).unwrap(), Vec::new());
    world.wait(1);
    let stale: Vec<UploadId> = block_on(world.uploads().stale()).unwrap().into_iter().map(|u| u.id).collect();
    assert_eq!(stale, [undeployed.id]);
    for upload in block_on(world.uploads().stale()).unwrap() {
        block_on(world.uploads().remove(&upload, NO_BUCKET)).unwrap();
    }
    world.wait(23 * 60);
    let stale: Vec<UploadId> = block_on(world.uploads().stale()).unwrap().into_iter().map(|u| u.id).collect();
    assert_eq!(stale, [deployed.id], "its build never said it ended");
    let kept = block_on(world.deployments.revisions(&shop().id)).unwrap();
    assert_eq!(kept.len(), 1);
}

#[test]
fn says_whether_an_archive_is_awaited_before_any_of_it_is_read() {
    let world = World::new();
    let (upload, _) = world.upload(false);
    let awaited = |id: &UploadId, project: &str| {
        let project = ProjectId::parse(project).unwrap();
        block_on(world.uploads().awaited(&TeamId::first(), &project, id))
    };
    assert_eq!(awaited(&upload.id, "prj_shop").unwrap(), upload);
    let none = UploadId::parse("upl_none").unwrap();
    assert!(matches!(refused(awaited(&none, "prj_shop").unwrap_err()), UploadRefused::NotFound(_)));
    let others = refused(awaited(&upload.id, "prj_blog").unwrap_err());
    assert!(matches!(others, UploadRefused::NotFound(_)), "another project's: {others}");
    let (in_bucket, _) = world.upload(true);
    assert!(matches!(refused(awaited(&in_bucket.id, "prj_shop").unwrap_err()), UploadRefused::NotFound(_)));
    world.receive(&upload, b"abcd", DIGEST).unwrap();
    assert!(matches!(refused(awaited(&upload.id, "prj_shop").unwrap_err()), UploadRefused::Arrived(_)));
    let (late, _) = world.upload(false);
    world.wait(15);
    assert!(matches!(refused(awaited(&late.id, "prj_shop").unwrap_err()), UploadRefused::Late(_)));
}

#[test]
fn keeps_no_more_of_a_teams_folders_in_the_control_plane_than_its_share() {
    let world = World::new();
    for _ in 0..weft_domain::upload::MOST_HELD {
        world.upload(false);
    }
    let more = block_on(world.uploads().create(&shop(), 1, DIGEST, NO_BUCKET)).unwrap_err();
    assert_eq!(refused(more), UploadRefused::TooManyHeld);
    world.upload(true);
    world.wait(15);
    world.upload(false);
}

#[test]
fn a_deploy_from_a_folder_has_the_stops_its_project_had() {
    let world = World::new();
    let (upload, _) = world.upload(false);
    world.receive(&upload, b"abcd", DIGEST).unwrap();
    let (made, _) = world.deploy(&Project { stops: 2, ..shop() }, &upload).unwrap();
    assert_eq!(made.stops, 2);
}
