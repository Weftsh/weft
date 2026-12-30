//! The demo's deployments: one that is live, one that is ready, one that failed and one that is always building.

use std::time::Duration;

use weft_contracts::{DeploymentView, Domains, ErrorCode, demo};
use weft_domain::{Project, Revision, RevisionId, RevisionStatus, Timestamp};

use super::build_logs;
use super::names::{API, BLOG, SHOP};
use crate::http::Failure;

/// How one of the demo's deployments stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Stands {
    /// Production serves it.
    Live,
    Ready,
    Failed,
    Building,
}

#[derive(Debug)]
pub(super) struct Sample {
    pub(super) id: &'static str,
    /// Its project's name.
    pub(super) project: &'static str,
    branch: &'static str,
    commit: &'static str,
    title: &'static str,
    pub(super) stands: Stands,
    /// How long before the one that is building it was made, in hours.
    hours_before: u64,
}

impl Sample {
    pub(super) fn made_at(&self, now: Timestamp) -> Timestamp {
        build_logs::began(now).minus(Duration::from_secs(self.hours_before * 60 * 60))
    }
}

/// Every deployment there is, a project's newest first.
const ALL: [Sample; 8] = [
    Sample {
        id: "rev_demoshop4",
        project: SHOP.name,
        branch: "faster-checkout",
        commit: "5d0c1b7e92fa4386d1c05b9e7a3f28640bd9e1c7",
        title: "Pay in one step instead of three",
        stands: Stands::Building,
        hours_before: 0,
    },
    Sample {
        id: "rev_demoshop3",
        project: SHOP.name,
        branch: "gift-cards",
        commit: "a83e6f10c4b92d7758e3f1a06cd4b52997e08f3d",
        title: "Sell gift cards",
        stands: Stands::Ready,
        hours_before: 5,
    },
    Sample {
        id: "rev_demoshop2",
        project: SHOP.name,
        branch: "main",
        commit: "1f74b9d3e805ac62f94d7e1b30c6a8525eb7d094",
        title: "Show what is left in stock",
        stands: Stands::Live,
        hours_before: 2 * 24,
    },
    Sample {
        id: "rev_demoshop1",
        project: SHOP.name,
        branch: "main",
        commit: "c26a05e8f7d14b3990be62c8a1f5d37e4b80f96a",
        title: "Search by colour and size",
        stands: Stands::Ready,
        hours_before: 13 * 24,
    },
    Sample {
        id: "rev_demoapi2",
        project: API.name,
        branch: "main",
        commit: "7be93d42a06f5c18e2d7094bfa61c835d9e27f0b",
        title: "Answer a list of orders in pages",
        stands: Stands::Live,
        hours_before: 4 * 24,
    },
    Sample {
        id: "rev_demoapi1",
        project: API.name,
        branch: "main",
        commit: "e09d5c7a3b186f42d5a9c0e7f3812b64ad7c95e1",
        title: "Take an order twice without charging twice",
        stands: Stands::Ready,
        hours_before: 17 * 24,
    },
    Sample {
        id: "rev_demoblog2",
        project: BLOG.name,
        branch: "posts-from-the-api",
        commit: "38f1e6ac9d7250b4c8e3a96f0d15b72e6c4a80d9",
        title: "Read the posts from the API instead of from files",
        stands: Stands::Failed,
        hours_before: 3,
    },
    Sample {
        id: "rev_demoblog1",
        project: BLOG.name,
        branch: "main",
        commit: "94c7d20b5ea8f361c0b7e49d8f2a6153e7d90b4c",
        title: "A page for each author",
        stands: Stands::Live,
        hours_before: 22 * 24,
    },
];

/// `project`'s, the newest first.
pub(super) fn of(project: &Project, now: Timestamp) -> Vec<DeploymentView> {
    let its = ALL.iter().filter(|sample| sample.project == project.name.as_str());
    its.filter_map(|sample| view(project, sample, now)).collect()
}

/// `project`'s deployment `id`, or the 404 of an id from anywhere else.
pub(super) fn named(project: &Project, id: &str) -> Result<&'static Sample, Failure> {
    let its = ALL.iter().find(|sample| sample.id == id && sample.project == project.name.as_str());
    its.ok_or_else(|| Failure::new(ErrorCode::NotFound, format!("no deployment {id} in this project")))
}

/// `None` were a sample's id none that a deployment can have: a test finds all of them.
fn view(project: &Project, sample: &Sample, now: Timestamp) -> Option<DeploymentView> {
    let revision = Revision {
        id: RevisionId::parse(sample.id).ok()?,
        project: project.id.clone(),
        branch: sample.branch.to_owned(),
        environment: project.environment_for(sample.branch),
        promoted_from: None,
        stops: 0,
        commit: Some(sample.commit.to_owned()),
        commit_message: Some(sample.title.to_owned()),
        status: match sample.stands {
            Stands::Live | Stands::Ready => RevisionStatus::Ready,
            Stands::Failed => RevisionStatus::Failed,
            Stands::Building => RevisionStatus::Building,
        },
        failure: (sample.stands == Stands::Failed).then(build_logs::failure),
        warnings: Vec::new(),
        running: None,
        smoke: None,
        github: None,
        created_at: sample.made_at(now),
        removed: None,
    };
    let domains = Domains {
        platform: demo::APPS_DOMAIN.to_owned(),
        previews: format!("preview.{}", demo::APPS_DOMAIN),
    };
    let mut view = DeploymentView::of(project, &revision, sample.stands == Stands::Live, &domains);
    view.refresh_timeline(now);
    Some(view)
}
