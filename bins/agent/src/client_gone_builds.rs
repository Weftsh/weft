//! Which of the builds this server holds are gone (decision 0258).

use std::collections::BTreeSet;

use weft_contracts::gone_builds::{GONE_BUILDS_ROUTE, GoneBuilds, HeldBuild, HeldBuilds};
use weft_contracts::{ApiError, Upstreams};

use super::Client;

impl Client {
    /// Those of `held`, each a `<project>/<revision>`, that the control plane says are gone.
    pub(crate) fn gone_builds(&self, held: &[String]) -> Result<BTreeSet<String>, ApiError> {
        let build = |(project, revision): (&str, &str)| HeldBuild {
            project: project.into(),
            revision: revision.into(),
        };
        let builds: Vec<_> = held.iter().filter_map(|held| held.split_once('/')).map(build).collect();
        let asked = HeldBuilds { server: self.server.as_str().into(), builds: builds.into() };
        let answer: GoneBuilds = self.post(GONE_BUILDS_ROUTE.1, &asked)?;
        Ok(answer.gone.iter().map(|gone| Upstreams::key(&gone.project, &gone.revision)).collect())
    }
}
