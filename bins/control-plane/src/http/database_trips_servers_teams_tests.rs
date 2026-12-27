//! What a team is answered of one of its servers is read of that team alone: two teams in one database, each with an app
//! placed, one that moves and one that is spread, and no statement of a look at one server takes every team's.

use std::collections::BTreeSet;

use axum::http::{Method, StatusCode, header};
use serde_json::Value;
use weft_domain::{Spread, SpreadPhase, failover};
use weft_ports::SpreadStore as _;

use super::super::super::super::session_tests::{cookie, send, signed_in};
use super::super::super::relay::{Relay, new_database};
use super::super::super::teams::plane;
use super::{Team, read_by_team};

impl Team<'_> {
    /// Its app `app`, placed on its first server and spread to its second.
    pub(super) async fn spreads(&self, app: &str) {
        let (its, now) = (self.stays(app).await, self.state.clock.now());
        let spread = Spread {
            team: self.id(),
            project: its.id,
            server: self.server(2),
            memory_mb: 512,
            phase: SpreadPhase::Starting,
            made_at: now,
            left_at: None,
        };
        assert!(self.state.servers.spread(spread, failover::cutoff(now)).await.unwrap());
    }
}

/// The relay keeps a long statement from its last `FROM` on, so a team's placements, by its servers, are seen as a read of
/// `servers`: the apps in each answer say that they were read. A read of the whole table has no other `FROM` after it.
#[tokio::test]
async fn no_statement_of_a_diagnosis_or_a_refused_removal_reads_what_every_team_has() {
    let relay = Relay::to(&new_database("server_own_rows").await).await;
    let state = plane(&relay.url).await;
    let ours = Team::of(&state, "octocat", 4_096).await;
    let theirs = Team::of(&state, "hubot", 4_096).await;
    for team in [&ours, &theirs] {
        team.stays("stays").await;
        // Before the move: nothing starts to spread to a server while an app moves there.
        team.spreads("spread").await;
        team.moves("moving").await;
    }
    state.accounts().add_member(&ours.id(), "octocat").await.unwrap();
    let jar = cookie(&signed_in(&state, "octocat").await);
    let asks = async |method: Method, what: &str| {
        relay.take();
        let headers = [(header::COOKIE, jar.as_str()), (header::ORIGIN, "http://cp.weft.test")];
        let path = format!("/v1/servers/{}/{what}", ours.server(1));
        let sent = send(&ours.app, method, &path, &headers, None).await;
        let said: Value = serde_json::from_slice(&sent.body).unwrap();
        (sent.status, said, read_by_team(&relay, what))
    };

    let (status, said, read) = asks(Method::GET, "diagnose").await;
    assert_eq!(status, StatusCode::OK, "{said}");
    let apps: Vec<&str> =
        said["apps"].as_array().unwrap().iter().map(|a| a["project"].as_str().unwrap()).collect();
    assert_eq!(apps, ["moving", "spread", "stays"]);
    assert_eq!(read, BTreeSet::new());

    let (status, said, read) = asks(Method::POST, "remove").await;
    assert_eq!(status, StatusCode::CONFLICT, "{said}");
    assert!(said.to_string().contains("still runs 3 app(s)"), "{said}");
    assert_eq!(read, BTreeSet::from(["placements", "spreads", "moves"]));
}
