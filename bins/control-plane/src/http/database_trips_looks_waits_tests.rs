//! What a look reads while a build waits that its server cannot take, on a real Postgres (decision 0043): the three reads
//! of `anything_here`, held to `specs/tla/HeldClaim.tla` where something changes after the last of them.

use std::sync::Arc;

use weft_adapter_fakes::{FakeStripe, PLAN_PRICE};
use weft_domain::{PlanStanding, ServerLabel, TeamBilling};
use weft_ports::ServerStore as _;

use super::super::super::billing::tests::SECRET;
use super::super::MOST_CALLS;
use super::super::relay::Counted;
use super::*;

/// How the reads of what was removed and of the plan begin, each with the table it is of. The first of the three, which is
/// `projects.list`'s, is told by what only it reads.
const REMOVED: (&str, &str) = ("revisions", "SELECT id FROM revisions WHERE id = ANY");
const PLAN: (&str, &str) = ("billing", "SELECT % FROM billing WHERE team = ");

/// Two teams of one server each that takes no previews, and where `billed`, octocat's plan on.
async fn planes(name: &str, billed: bool) -> (String, AppState<Postgres>) {
    let (database, mut state) = two_teams(name, 1).await;
    if billed {
        let plan = TeamBilling { standing: PlanStanding::Active, ..TeamBilling::new(team("octocat")) };
        weft_testkit::billing_store::save(&*state.billing, &plan).await;
        state = state.with_stripe(Arc::new(FakeStripe::default()), SECRET, PLAN_PRICE);
    }
    (database, state)
}

/// A preview of `login`'s, which waits.
async fn a_preview(state: &AppState<Postgres>, login: &str) {
    let project = project(state, login).await;
    state.builds().deploy(&project, "feature/waits", None).await.unwrap();
}

/// From here on `(table, words)` is read through `does`, a function's body that runs once such a read has begun.
fn as_it_reads((table, words): (&str, &str), does: &str) -> String {
    format!(
        "CREATE FUNCTION reads_{table}() RETURNS boolean LANGUAGE plpgsql AS $$ BEGIN \
         IF current_query() LIKE '{words}%' THEN {does} END IF; RETURN true; END $$; \
         ALTER TABLE {table} RENAME TO {table}_kept; \
         CREATE VIEW {table} AS SELECT * FROM {table}_kept WHERE (SELECT reads_{table}())"
    )
}

/// `NeverSleepsOnNews`: what the claim decided by is old as the label comes, and nothing tells of the label again.
#[tokio::test]
async fn a_change_after_the_last_read_and_before_the_claim_waits_wakes_it() {
    for (billed, last) in [(false, REMOVED), (true, PLAN)] {
        let (database, state) = planes("waits_between", billed).await;
        let agent = Agent::of(&state, "octocat", 0);
        let etag = agent.table().await;
        a_preview(&state, "octocat").await;
        run(&database, "CREATE TABLE gate (open boolean); CREATE SEQUENCE looks; SELECT nextval('looks')")
            .await;
        let waits = "PERFORM nextval('looks'); \
            WHILE NOT EXISTS (SELECT 1 FROM gate) LOOP PERFORM pg_sleep(0.01); END LOOP;";
        run(&database, &as_it_reads(last, waits)).await;
        let labels = async {
            looking(&database, 1).await;
            let (its, server) = (team("octocat"), ServerId::parse("srv_octocat_0").unwrap());
            assert!(state.servers.label(&its, &server, ServerLabel::every()).await.unwrap());
            state.changes.announce(Some(&its)).await;
            run(&database, OPEN).await;
        };
        let began = Instant::now();
        // A claim that does not make this read is answered, and nothing would come to the gate.
        let both = async { tokio::join!(agent.asks(Some((20, &etag))), labels) };
        let ended = tokio::time::timeout(Duration::from_secs(15), both).await;
        let ((status, answer), ()) = ended.unwrap_or_else(|_| panic!("no claim read {}", last.0));
        assert_eq!(status, StatusCode::OK, "{answer}");
        assert!(answer["job"].is_object(), "after {}: {answer}", last.0);
        assert!(began.elapsed() < Duration::from_secs(10), "after {}: only as its hold ran out", last.0);
    }
}

#[tokio::test]
async fn any_of_the_three_reads_that_fails_is_answered_503_and_hands_out_nothing() {
    let (database, state) = planes("waits_fail", true).await;
    let agent = Agent::of(&state, "octocat", 0);
    let etag = agent.table().await;
    // Production's, which is this server's to take, so that a read passed over would hand it out.
    agent.deploys(&project(&state, "octocat").await).await;
    let fails = |of: (&str, &str)| as_it_reads(of, "RAISE EXCEPTION 'it is away';");
    let back = |(table, _): (&str, &str)| {
        format!("DROP VIEW {table}; ALTER TABLE {table}_kept RENAME TO {table}; DROP FUNCTION reads_{table}")
    };
    let list = (
        "ALTER TABLE aliases RENAME COLUMN passed_over TO gone".to_owned(),
        "ALTER TABLE aliases RENAME COLUMN gone TO passed_over".to_owned(),
    );
    for (which, (away, back)) in
        [("list", list), ("removed", (fails(REMOVED), back(REMOVED))), ("plan", (fails(PLAN), back(PLAN)))]
    {
        run(&database, &away).await;
        let (status, answer) = agent.asks(Some((20, &etag))).await;
        assert_eq!((status, answer.get("job")), (StatusCode::SERVICE_UNAVAILABLE, None), "{which}: {answer}");
        run(&database, &back).await;
    }
    run(&database, "DO $$ BEGIN ASSERT (SELECT attempts FROM jobs) = 0; END $$").await;
    assert!(agent.claims().await["job"].is_object(), "it waited all along");
}

/// What a claim of octocat's costs that is answered with nothing, once its connection has seen its statements.
async fn costs(relay: &Relay, agent: &Agent<'_>) -> Counted {
    for _ in 0..MOST_CALLS {
        relay.take();
        assert_eq!(agent.claims().await, json!({}));
        let made = relay.take();
        if !made.prepares() {
            return made;
        }
    }
    panic!("still prepares a statement after {MOST_CALLS} times");
}

#[tokio::test]
async fn a_build_that_waits_in_one_team_costs_the_servers_of_another_no_statement() {
    let (database, deploying) = two_teams("waits_teams", 1).await;
    let relay = Relay::to(&database).await;
    let state = teams::plane(&relay.url).await;
    let agent = Agent::of(&state, "octocat", 0);
    let none = costs(&relay, &agent).await;
    a_preview(&deploying, "hubot").await;
    let theirs = costs(&relay, &agent).await;
    assert_eq!(theirs.trips, none.trips);
    a_preview(&deploying, "octocat").await;
    let ours = costs(&relay, &agent).await;
    let mut more = ours.trips.clone();
    for trip in &none.trips {
        more.remove(more.iter().position(|its| its == trip).unwrap());
    }
    assert!(!more.contains(&Trip::Ran("BEGIN".to_owned())), "no transaction: {more:?}");
    assert_eq!(more.len(), 2, "the projects' list, and what was removed: {more:?}");
}
