//! The demo's projects, by the names and ids that all its samples know them by.

use weft_application::ProjectError;

use crate::http::Failure;

/// One project of the demo's.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Sample {
    pub(super) id: &'static str,
    pub(super) name: &'static str,
    pub(super) repo: &'static str,
}

pub(super) const SHOP: Sample = Sample { id: "prj_demoshop", name: "shop", repo: "weft-demo/sample-shop" };
pub(super) const API: Sample = Sample { id: "prj_demoapi1", name: "api", repo: "weft-demo/sample-api" };
pub(super) const BLOG: Sample = Sample { id: "prj_demoblog", name: "blog", repo: "weft-demo/sample-blog" };

/// Every project there is, as they are listed.
pub(super) const PROJECTS: [&Sample; 3] = [&SHOP, &API, &BLOG];

/// The project called `name`, or the 404 a team without it gets.
pub(super) fn named(name: &str) -> Result<&'static Sample, Failure> {
    PROJECTS.into_iter().find(|sample| sample.name == name).ok_or_else(|| unknown(name))
}

pub(super) fn unknown(name: &str) -> Failure {
    ProjectError::NotFound(name.to_owned()).into()
}
