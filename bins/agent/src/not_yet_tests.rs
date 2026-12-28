//! What a read of the routing table changes at once, and what waits for the next pass over the apps, against the agent's
//! own loops (`specs/tla/HeldRevision.tla`).

use serde_json::{Value, json};

use super::following::{Plane, SLOW_WEB, Server, build_web, serves, with_slow};
use crate::Agent;
use crate::claimed::beside_a_job::{soon, stays};

/// Production of prj_1 at `revision` beside the slow app, for the team's members alone where it is `private`.
fn shop(revision: &str, private: bool) -> Value {
    let mut table = with_slow(revision);
    if private {
        table["access"] = json!([{"project": "prj_1", "allowed": ["lin"], "protect_production": true}]);
    }
    table
}

/// A server that runs prj_1's `rev_1`, a web app as its `rev_2` is, and the slow app.
fn server(name: &str) -> Server {
    let server = Server::new(name, shop("rev_1", false), Plane::default());
    build_web(&server.data, "prj_1", "rev_1");
    build_web(&server.data, "prj_1", "rev_2");
    server
}

fn private(agent: &Agent) -> bool {
    agent.last_routes().is_some_and(|table| !table.access.is_empty())
}

fn listens(server: &Server, revision: &str) -> bool {
    let told = std::fs::read_to_string(server.data.path().join("upstreams.json")).unwrap_or_default();
    told.contains(&format!("prj_1/{revision}"))
}

/// Has the house-keeping wait for the slow app, which crashed, from now on.
fn waits_for_the_slow_app(server: &Server) {
    soon("the apps never ran", || listens(server, "rev_1") && server.agent.table.gone_over().is_some());
    server.runtime.all_listen_but(&[SLOW_WEB]);
    server.runtime.exit(SLOW_WEB, Some(1), "it crashed");
    soon("the slow app was never started again", || server.waits());
}

/// A rollback while another app is waited for: nothing starts what it names until then, so its visitors keep what they
/// had. Who may ask is no such change.
#[test]
fn a_rollback_while_another_app_is_waited_for_takes_visitors_from_nothing_that_answers() {
    let server = server("agent-not-yet-rollback");
    server.runs(|| {
        waits_for_the_slow_app(&server);
        // The first answers the claim, and is read by the claim loop; the next by the loop beside all else.
        for private_now in [true, false] {
            server.plane.routes(shop("rev_2", private_now));
            soon("who may ask waited for another app", || private(&server.agent) == private_now);
            assert!(serves(&server.agent, "rev_1"), "sent to a revision nothing starts");
        }
        assert!(stays(|| serves(&server.agent, "rev_1") && listens(&server, "rev_1")));
        assert!(server.waits(), "the slow app was not waited for any more");

        server.runtime.all_listen_but(&[]);
        soon("the rollback was never served", || serves(&server.agent, "rev_2") && listens(&server, "rev_2"));
    });
}

/// A server whose apps were gone over once, with prj_1's `rev_1` listening.
fn gone_over(name: &str) -> Server {
    let server = server(name);
    server.agent.sync().unwrap();
    assert!(listens(&server, "rev_1"));
    server
}

/// Beside a job no turn of the claim loop comes: the loop that keeps house writes what was left out.
#[test]
fn beside_a_job_a_rollback_is_served_by_the_first_pass_after_the_one_under_way() {
    let server = gone_over("agent-not-yet-job");
    let agent = &server.agent;
    agent.table.job_begins();
    server.plane.routes(shop("rev_2", true));
    let under_way = agent.apps.between_passes();
    agent.refresh_routes(true).unwrap();
    assert!(private(agent) && serves(agent, "rev_1"));
    assert!(
        agent.used_builds().unwrap().contains("prj_1/rev_2"),
        "its build may be deleted before it is served"
    );
    agent.keep_house();
    assert!(serves(agent, "rev_1"), "the pass under way has the table before");
    drop(under_way);

    agent.keep_house();
    assert!(serves(agent, "rev_2") && listens(&server, "rev_2") && !listens(&server, "rev_1"));
}

/// A preview's revision made production, say: it runs already.
#[test]
fn a_revision_that_answers_is_served_at_once_whatever_is_waited_for() {
    let server = gone_over("agent-not-yet-answers");
    let agent = &server.agent;
    let mut table = shop("rev_1", false);
    table["routes"].as_array_mut().unwrap().push(json!({"host": "two.weft.test", "project": "prj_1",
        "revision": "rev_2", "environment": "preview"}));
    server.plane.routes(table);
    agent.sync().unwrap();
    server.plane.routes(shop("rev_2", false));
    let _under_way = agent.apps.between_passes();
    server.read_beside();
    assert!(serves(agent, "rev_2"));
}

/// With nothing that answers, there is nothing to keep: the router waits for what is named now.
#[test]
fn an_app_that_answers_with_neither_revision_is_routed_as_the_table_says() {
    let server = gone_over("agent-not-yet-neither");
    server.runtime.exit("prj_1.rev_1.web", Some(1), "it crashed");
    let agent = &server.agent;
    agent.apps.publish_what_runs().unwrap();
    server.plane.routes(shop("rev_2", false));
    let _under_way = agent.apps.between_passes();
    server.read_beside();
    assert!(serves(agent, "rev_2"));
}

/// The router holds a leaving app's visitors until it has stopped, which the pass under way does not do.
#[test]
fn an_app_that_is_to_leave_beside_a_job_is_let_go_of_by_the_first_pass_after_the_one_under_way() {
    let server = gone_over("agent-not-yet-leaves");
    let agent = &server.agent;
    let leaves = || agent.last_routes().unwrap().routes[0].moving.is_some();
    agent.table.job_begins();
    let mut table = shop("rev_1", false);
    table["routes"][0]["moving"] = json!({"part": "leaving", "id": "mov_1"});
    server.plane.routes(table);
    let under_way = agent.apps.between_passes();
    agent.refresh_routes(true).unwrap();
    assert!(!leaves(), "its visitors are held for as long as another app takes to listen");
    drop(under_way);

    agent.keep_house();
    assert!(leaves() && !listens(&server, "rev_1"));
}
