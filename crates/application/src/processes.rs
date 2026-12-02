//! Which processes a server should run, and what to change to get there. A server runs every service of
//! every revision its routing table points at; anything else it runs is stopped. Pure: the agent reads
//! the table and the runtime, and does what the plan says.

use std::collections::BTreeSet;

use weft_domain::{DeploySpec, Service, ServiceKind};
use weft_ports::ProcessStatus;

/// One service of a routed revision.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WantedProcess {
    pub id: String,
    pub project: String,
    pub revision: String,
    pub service: Service,
}

impl WantedProcess {
    pub fn is_web(&self) -> bool {
        self.service.kind == ServiceKind::Web
    }
}

/// A process's id on its server: `<project>.<revision>.<service>`.
pub fn process_id(project: &str, revision: &str, service: &str) -> String {
    format!("{project}.{revision}.{service}")
}

/// The services of every routed revision, once each (production and a preview can share a revision),
/// sorted by id.
pub fn wanted_processes<'a>(
    routed: impl IntoIterator<Item = (&'a str, &'a str, &'a DeploySpec)>,
) -> Vec<WantedProcess> {
    let mut wanted: Vec<WantedProcess> = routed
        .into_iter()
        .flat_map(|(project, revision, spec)| {
            spec.services.iter().map(move |service| WantedProcess {
                id: process_id(project, revision, &service.name),
                project: project.to_owned(),
                revision: revision.to_owned(),
                service: service.clone(),
            })
        })
        .collect();
    wanted.sort_by(|a, b| a.id.cmp(&b.id));
    wanted.dedup_by(|a, b| a.id == b.id);
    wanted
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ProcessPlan {
    /// Wanted, and not running: never started, or exited.
    pub start: Vec<String>,
    /// Running or exited, and no longer wanted.
    pub stop: Vec<String>,
}

pub fn plan_processes(wanted: &[WantedProcess], actual: &[(String, ProcessStatus)]) -> ProcessPlan {
    let wanted_ids: BTreeSet<&str> = wanted.iter().map(|w| w.id.as_str()).collect();
    let running: BTreeSet<&str> = actual
        .iter()
        .filter(|(_, status)| *status == ProcessStatus::Running)
        .map(|(id, _)| id.as_str())
        .collect();
    ProcessPlan {
        start: wanted_ids.iter().filter(|id| !running.contains(*id)).map(|id| (*id).to_owned()).collect(),
        stop: actual
            .iter()
            .filter(|(id, _)| !wanted_ids.contains(id.as_str()))
            .map(|(id, _)| id.clone())
            .collect(),
    }
}

#[cfg(test)]
#[path = "processes_tests.rs"]
mod tests;
