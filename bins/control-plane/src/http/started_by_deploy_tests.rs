//! A stopped app runs again as the deploy that somebody asked for since goes live, and by nothing else: `StartedOnPurpose`
//! and `DeployStarts` in `specs/tla/ProjectStop.tla`, through the calls people and servers make.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::Router;
use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use weft_adapter_fakes::{ManualClock, MemoryChangeFeed};
use weft_application::{BuildNotes, Ended};
use weft_domain::{
    BuildEnd, Job, JobId, ProjectSlug, RevisionId, ServerId, Stop, TeamId, Timestamp, UploadId,
};
use weft_ports::{ChangeFeed, Clock, DeploymentStore, JobQueue, ProjectStore, UNTOLD_AFTER};
use weft_testkit::block_on;

use super::super::router;
use super::super::tests::{State, agent, authed, state};
use super::*;
use crate::hooks::{deploy_reported, fail_quiet_deploys};

const DEPLOYS: &str = "/v1/projects/shop/deployments";

/// `shop`, live and then stopped.
struct Shop {
    state: State,
    app: Router,
    clock: Arc<ManualClock>,
    /// Whether `shop` ran, each time its team's servers were told to read their tables again.
    told: Arc<Mutex<Vec<bool>>>,
}

impl Shop {
    async fn stopped() -> Self {
        let clock = Arc::new(ManualClock::at(1_000_000));
        let (mut state, feed, told) = (state(), MemoryChangeFeed::default(), Arc::default());
        state.clock = clock.clone();
        state.changes = crate::changes::Changes::shared(feed.clone()).await.unwrap();
        let shop = Self { app: router(state.clone()), state, clock, told };
        shop.ask("/v1/projects", json!({"name": "shop", "repo": "acme/shop"})).await;
        let first = shop.deploys().await;
        assert_eq!(shop.reports(&shop.claims().await, json!({"succeeded": true})).await, StatusCode::OK);
        assert_eq!(shop.live().await, Some(first));
        shop.stops();
        let (projects, told) = (shop.state.projects.clone(), shop.told.clone());
        let hears = Arc::new(move |_| {
            let runs = block_on(projects.list(&TeamId::first())).unwrap()[0].stopped.is_none();
            told.lock().unwrap().push(runs);
        });
        drop(feed.listen(hears).await.unwrap());
        shop
    }

    fn stops(&self) {
        let name = ProjectSlug::parse("shop").unwrap();
        self.state.projects.stop_project(&TeamId::first(), &name, "ana", self.state.clock.now(), [].into());
    }

    async fn ask(&self, path: &str, body: Value) -> Value {
        let (status, answer) = authed(&self.app, Method::POST, path, Some(body)).await;
        assert!(status.is_success(), "{path}: {status} {answer}");
        answer
    }

    async fn deploys(&self) -> RevisionId {
        RevisionId::parse(self.ask(DEPLOYS, json!({})).await["id"].as_str().unwrap()).unwrap()
    }

    /// The build `srv_1` is handed.
    async fn claims(&self) -> Job {
        let (_, claimed) = agent(&self.app, "/v1/agent/claim", json!({"server": "srv_1"})).await;
        let id = JobId::parse(claimed["job"]["id"].as_str().unwrap()).unwrap();
        self.state.jobs.get(&id).await.unwrap().unwrap()
    }

    async fn reports(&self, job: &Job, mut said: Value) -> StatusCode {
        said["server"] = json!("srv_1");
        agent(&self.app, &format!("/v1/agent/jobs/{}/report", job.id), said).await.0
    }

    /// `job` was built and its deploy goes live, and the control plane does nothing yet of what follows.
    async fn goes_live(&self, job: &Job) -> Revision {
        let (server, said) = (ServerId::parse("srv_1").unwrap(), BuildNotes::default());
        let reported = self.state.builds().report_of(job, &server, BuildEnd::Ready, said).await.unwrap();
        assert_eq!(self.live().await.as_ref(), Some(&reported.revision.id));
        reported.revision
    }

    async fn project(&self) -> Project {
        self.state.projects().get(&TeamId::first(), "shop").await.unwrap()
    }

    async fn stop(&self) -> Option<Stop> {
        self.project().await.stopped
    }

    async fn live(&self) -> Option<RevisionId> {
        let id = self.project().await.id;
        self.state.deployments.alias(&id).await.unwrap().current().cloned()
    }

    /// Whether the queue still holds the end of a build, for a look to hand out again.
    fn held(&self) -> bool {
        let later = Timestamp::from_millis(self.clock.now().as_millis() + 3_600_000);
        self.state.jobs.to_carry_on(later)
    }

    /// The next look at the queue that finds what was left undone.
    async fn looks(&self) {
        self.clock.advance(UNTOLD_AFTER + Duration::from_secs(1));
        fail_quiet_deploys(&self.state).await;
    }

    fn told(&self) -> Vec<bool> {
        std::mem::take(&mut *self.told.lock().unwrap())
    }
}

#[tokio::test]
async fn a_deploy_from_the_repository_or_a_folder_starts_the_app_as_it_goes_live_and_not_before() {
    for folder in [false, true] {
        let shop = Shop::stopped().await;
        let mut body = json!({});
        if folder {
            let (archive, team) = (b"a folder, packed", TeamId::first());
            let digest = weft_adapter_crypto::sha256_hex(archive);
            let made = json!({"bytes": archive.len(), "sha256": digest});
            body = json!({"upload": shop.ask("/v1/projects/shop/uploads", made).await["id"]});
            let id = UploadId::parse(body["upload"].as_str().unwrap()).unwrap();
            shop.state.uploads().receive(&team, &id, archive.to_vec(), &digest).await.unwrap();
        }
        let deploy = shop.ask(DEPLOYS, body).await["id"].as_str().map(|id| RevisionId::parse(id).unwrap());
        assert_eq!(shop.stop().await.unwrap().starts_with, deploy);
        let job = shop.claims().await;
        assert_eq!(shop.stop().await.unwrap().starts_with, deploy, "it is stopped as it builds");
        shop.told();
        assert_eq!(shop.reports(&job, json!({"succeeded": true})).await, StatusCode::OK);
        assert_eq!((shop.stop().await, shop.live().await), (None, deploy));
        assert_eq!(shop.told().first(), Some(&true), "its servers are told once it is started");
        assert!(!shop.held());
    }
}

/// The control plane stops between the two writes, or its store fails: the look at the queue tells the servers itself, for
/// no report comes.
#[tokio::test]
async fn a_start_that_was_lost_as_its_deploy_went_live_is_made_up_for() {
    for store_fails in [false, true] {
        let shop = Shop::stopped().await;
        shop.deploys().await;
        let job = shop.claims().await;
        let project = shop.project().await;
        let live = shop.goes_live(&job).await;
        if store_fails {
            shop.state.projects.fail(true);
            deploy_reported(&shop.state, Ended::of(&job, live), Some(project)).await;
            shop.state.projects.fail(false);
        }
        assert!(shop.stop().await.is_some() && shop.held(), "it is not started, and not let go of");
        shop.told();
        shop.looks().await;
        assert_eq!(shop.stop().await, None);
        assert_eq!(shop.told().last(), Some(&true), "told after the start");
        assert!(!shop.held());
    }
}

/// What a report read of the project says that it was stopped, and not reliably by which deploy it starts.
#[tokio::test]
async fn a_deploy_noted_after_its_report_read_the_project_starts_it_too() {
    let shop = Shop::stopped().await;
    let read = shop.project().await;
    shop.deploys().await;
    let job = shop.claims().await;
    let live = shop.goes_live(&job).await;
    assert_eq!(read.stopped.as_ref().unwrap().starts_with, None);
    deploy_reported(&shop.state, Ended::of(&job, live), Some(read)).await;
    assert_eq!(shop.stop().await, None);
}

#[tokio::test]
async fn an_app_stays_stopped_by_a_deploy_that_failed_or_was_skipped() {
    for end in [json!({"succeeded": false, "detail": "no"}), json!({"succeeded": false, "skipped": "no"})] {
        let shop = Shop::stopped().await;
        shop.deploys().await;
        let (job, before) = (shop.claims().await, shop.stop().await);
        assert_eq!(shop.reports(&job, end.clone()).await, StatusCode::OK);
        assert_eq!(shop.stop().await, before, "{end}");
        assert!(before.is_some() && !shop.held(), "{end}");
    }
}

#[tokio::test]
async fn an_app_stays_stopped_by_a_deploy_that_is_ready_where_production_was_rolled_back() {
    let shop = Shop::stopped().await;
    shop.state.projects.start(&shop.project().await.id).await.unwrap();
    shop.deploys().await;
    shop.reports(&shop.claims().await, json!({"succeeded": true})).await;
    shop.ask("/v1/projects/shop/rollback", json!({})).await;
    shop.stops();
    let deploy = shop.deploys().await;
    let (job, live, before) = (shop.claims().await, shop.live().await, shop.stop().await);
    assert_eq!(shop.reports(&job, json!({"succeeded": true})).await, StatusCode::OK);
    let ended = shop.state.deployments.revision(&shop.project().await.id, &deploy).await.unwrap().unwrap();
    assert_eq!(ended.status, RevisionStatus::Ready);
    assert_eq!((shop.live().await, shop.stop().await), (live, before.clone()));
    assert!(before.is_some_and(|stop| stop.starts_with == Some(deploy)) && !shop.held());
}

/// `ProjectStopMC.must-fail-any.cfg` lets whatever goes live start the app: here one that went live right before the stop.
#[tokio::test]
async fn an_app_that_was_stopped_again_since_stays_stopped() {
    let shop = Shop::stopped().await;
    shop.deploys().await;
    let job = shop.claims().await;
    let live = shop.goes_live(&job).await;
    shop.stops();
    let before = shop.stop().await;
    assert_eq!(before.as_ref().unwrap().starts_with, None);
    let project = Some(shop.project().await);
    deploy_reported(&shop.state, Ended::of(&job, live), project).await;
    assert_eq!(shop.stop().await, before);
    assert!(!shop.held(), "it is done: nothing is left to start");
}
