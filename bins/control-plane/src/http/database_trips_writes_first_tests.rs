//! A report of the first app that goes live of a team with no plan, which is judged in the team's turn.

use serde_json::json;
use weft_application::ServerKeys;
use weft_domain::{ServerId, TeamId};
use weft_ports::{Clock as _, JobQueue as _};

use super::super::relay::run;
use super::super::teams;
use super::{REPORT_FIRST, World};
use crate::state::{AppState, Postgres};

/// Whose team has no plan, and its server.
pub(super) const LOGIN: &str = "ada";
pub(super) const SERVER: &str = "srv_ada_0";

/// What the agent of `SERVER` calls with.
pub(super) fn key_of(state: &AppState<Postgres>) -> String {
    let (team, server) = (team(), ServerId::parse(SERVER).unwrap());
    format!("Bearer {}", ServerKeys { auth: state.server_keys.as_ref() }.issue(&team, &server))
}

fn team() -> TeamId {
    TeamId::parse(&format!("team_{LOGIN}")).unwrap()
}

impl World {
    /// The first app that goes live of `LOGIN`'s team, which has no plan and nothing live.
    pub(super) async fn first_app(&mut self) {
        let theirs = format!("project IN (SELECT id FROM projects WHERE team = 'team_{LOGIN}')");
        for table in ["aliases", "revisions"] {
            run(&self.database, &format!("DELETE FROM {table} WHERE {theirs}")).await;
        }
        let project = self.state.projects().get(&team(), teams::PROJECT).await.unwrap();
        let (first, _) = self.state.builds().deploy(&project, "main", None).await.unwrap();
        let server = ServerId::parse(SERVER).unwrap();
        let (now, lease) = (self.state.clock.now(), self.state.build_policy.lease);
        let job = self
            .state
            .jobs
            .claim(&server, std::slice::from_ref(&project.id), now, lease, &|_| true)
            .await
            .unwrap()
            .unwrap();
        let report = json!({"server": SERVER, "succeeded": true, "commit": "a".repeat(40),
            "commit_message": "Sell shoes", "running": {"site": {"kind": "server", "command": "npm start"}}});
        self.ask(REPORT_FIRST, job.id.as_str(), Some(report)).await;
        let production = self.state.deployments().list(&project.id).await.unwrap().production;
        assert_eq!(production, Some(first.id), "after {REPORT_FIRST}");
    }
}
