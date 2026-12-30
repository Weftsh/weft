//! How much of the database a pass over the webhooks' outbox takes (decision 1288): of ten connections the two the loops
//! share, however many deliveries are due, and none while an endpoint is asked. And what a wait for one of the two may
//! not do to a delivery (`specs/tla/WebhookLease.tla`).

use std::sync::{Arc, Mutex};
use std::time::Duration;

use tokio::sync::{Semaphore, SemaphorePermit};
use tokio::time::Instant;
use weft_adapter_fakes::{FakeBuckets, ManualClock};
use weft_adapter_postgres::Shares;
use weft_application::DeliveryPass;
use weft_domain::{
    TeamId, WEBHOOK_ID_HEADER, WEBHOOK_LEASE, WEBHOOK_POST_WITHIN, WebhookDeliveryStatus, WebhookEventType,
};
use weft_ports::{WebhookPostError, WebhookPoster};
use weft_testkit::time_that_ran::Limit;

use super::super::tests;
use super::relay::{Relay, new_database, run};
use super::sweep_places::stale_uploads;
use super::teams::{NOW, plane_sharing};
use crate::hooks::{deliver, send};
use crate::loop_places::Places;
use crate::state::{AppState, Postgres, Stores};
use crate::upload_sweep::sweep;

/// A few milliseconds: enough for all that may be asked beside something else to be.
const AWAY: Duration = Duration::from_millis(5);

/// What one pass takes.
const PER_PASS: usize = 20;

/// Every team's endpoint: each POST is written down, by its address and its message, and answered once `answers` lets it.
#[derive(Debug)]
struct Endpoints {
    asked: Mutex<Vec<(String, String)>>,
    answers: Semaphore,
}

impl Endpoints {
    fn that_answer(yes: bool) -> Arc<Self> {
        let answers = Semaphore::new(if yes { Semaphore::MAX_PERMITS } else { 0 });
        Arc::new(Self { asked: Mutex::default(), answers })
    }

    fn answer(&self) {
        self.answers.add_permits(Semaphore::MAX_PERMITS);
    }

    /// Where and what was POSTed, in order of the address.
    fn asked(&self) -> Vec<(String, String)> {
        let mut asked = self.asked.lock().unwrap().clone();
        asked.sort();
        asked
    }

    async fn until_asked(&self, times: usize) {
        while self.asked().len() < times {
            tokio::time::sleep(AWAY).await;
        }
    }
}

impl WebhookPoster for Endpoints {
    async fn post(&self, url: &str, headers: &[(&str, &str)], _body: &[u8]) -> Result<u16, WebhookPostError> {
        let message = headers.iter().find(|(name, _)| *name == WEBHOOK_ID_HEADER).unwrap().1;
        self.asked.lock().unwrap().push((url.to_owned(), message.to_owned()));
        if url.ends_with("/silent") {
            tokio::time::sleep(WEBHOOK_POST_WITHIN).await;
            return Err(WebhookPostError::TimedOut);
        }
        drop(self.answers.acquire().await);
        Ok(200)
    }
}

fn team(t: usize) -> TeamId {
    TeamId::parse(&format!("team_w{t}")).unwrap()
}

/// Has `each` deliveries due for a webhook of each of `teams`, at an address that ends in the team's word.
async fn due<S: Stores>(state: &AppState<S>, teams: &[&str], each: usize) {
    for (t, word) in teams.iter().enumerate() {
        let url = format!("https://hooks.example.com/{t}/{word}");
        let events = [WebhookEventType::DeploySucceeded];
        let hook = state.hooks().create(&team(t), &url, &events, true).await.unwrap().endpoint.id;
        for _ in 0..each {
            state.hooks().test(&team(t), &hook, None).await.unwrap();
        }
    }
}

/// How each delivery stands, with how often it was claimed and what a team reads of why, the teams in order.
async fn standing<S: Stores>(
    state: &AppState<S>,
    teams: usize,
) -> Vec<(WebhookDeliveryStatus, u32, Option<String>)> {
    let mut found = Vec::new();
    for t in 0..teams {
        for hook in state.hooks().list(&team(t)).await.unwrap() {
            let rows = state.hooks().deliveries(&team(t), &hook.id).await.unwrap();
            found.extend(rows.into_iter().map(|row| (row.status, row.tries, row.last_error)));
        }
    }
    found
}

/// A control plane that may open ten connections to a database that is `AWAY`, with `each` deliveries due for each of ten
/// teams, which `endpoints` take.
async fn far(what: &str, each: usize, endpoints: &Arc<Endpoints>) -> (Relay, AppState<Postgres>) {
    let url = new_database(&format!("webhook_places_{what}")).await;
    far_from(&url, each, endpoints).await
}

/// The same, of the database at `url`. All that is due is there before the relay counts.
async fn far_from(url: &str, each: usize, endpoints: &Arc<Endpoints>) -> (Relay, AppState<Postgres>) {
    due(&plane_sharing(url, Shares::default()).await, &["quick"; 10], each).await;
    let relay = Relay::slow(url, AWAY).await;
    let state = another(&relay, endpoints).await;
    (relay, state)
}

/// One more control plane on the same database.
async fn another(relay: &Relay, endpoints: &Arc<Endpoints>) -> AppState<Postgres> {
    let mut state = plane_sharing(&relay.url, Shares::of(10).unwrap()).await;
    state.webhook_sending.poster = endpoints.clone();
    state
}

const fn sent(sent: usize) -> DeliveryPass {
    DeliveryPass { sent, retrying: 0, gave_up: 0, let_go: 0 }
}

/// Until 27 December 2026 it had all ten.
#[tokio::test]
async fn a_pass_holds_two_connections_at_most_however_many_deliveries_are_due() {
    let endpoints = Endpoints::that_answer(true);
    let (relay, state) = far("most", 2, &endpoints).await;
    assert_eq!(send(&state).await, Ok(sent(PER_PASS)));
    assert_eq!(relay.most_out(), 2);
}

#[tokio::test]
async fn a_pass_and_the_uploads_sweep_at_once_hold_two_connections_at_most() {
    let endpoints = Endpoints::that_answer(true);
    let (url, buckets) = (new_database("webhook_places_and_sweep").await, Arc::new(FakeBuckets::default()));
    stale_uploads(&plane_sharing(&url, Shares::default()).await, &buckets, 32).await;
    let (relay, state) = far_from(&url, 2, &endpoints).await;
    let mut state = state.with_buckets(buckets);
    state.clock = Arc::new(ManualClock::at(NOW + 2 * 60 * 60 * 1_000));
    let (passed, swept) = tokio::join!(send(&state), sweep(&state));
    assert_eq!((passed, swept), (Ok(sent(PER_PASS)), 64));
    assert_eq!(relay.most_out(), 2);
}

/// Every delivery of the pass is out at once, too: no endpoint waits for another's answer.
#[tokio::test]
async fn no_connection_is_out_while_every_endpoint_is_asked_and_none_has_answered() {
    let endpoints = Endpoints::that_answer(false);
    let (relay, state) = far("silent", 2, &endpoints).await;
    let sending = tokio::spawn(async move { send(&state).await });
    let every_endpoint = async {
        endpoints.until_asked(PER_PASS).await;
        relay.all_given_back(0).await;
    };
    Limit::of(Duration::from_secs(15))
        .wait_for(every_endpoint)
        .await
        .expect("an endpoint waits for a place, or a place for an endpoint");
    assert!(!sending.is_finished());
    endpoints.answer();
    assert_eq!(sending.await.unwrap(), Ok(sent(PER_PASS)));
}

/// `specs/tla/WebhookLease.tla`: whichever of the two claimed a delivery, it alone sends it.
#[tokio::test]
async fn two_control_planes_that_send_at_once_send_each_delivery_once() {
    let endpoints = Endpoints::that_answer(true);
    let (relay, one) = far("two_planes", 6, &endpoints).await;
    let other = another(&relay, &endpoints).await;
    let mut all = DeliveryPass::default();
    // A pass that was not full leaves the rest to the next look, as when the two share what is due between them.
    for _ in 0..60 {
        if all.sent == 60 {
            break;
        }
        let (first, second) = tokio::join!(send(&one), send(&other));
        all = all.and(&first.unwrap()).and(&second.unwrap());
    }
    assert_eq!(all, sent(60));
    let asked = endpoints.asked();
    let mut once = asked.clone();
    once.dedup();
    assert_eq!((asked.len(), once.len()), (60, 60));
    let stands = standing(&one, 10).await;
    assert_eq!(stands, vec![(WebhookDeliveryStatus::Succeeded, 1, None); 60]);
}

/// Every end that says it went is refused for one team, and one webhook of another's cannot be read.
#[tokio::test]
async fn what_cannot_be_read_or_kept_holds_up_no_other_delivery_and_gives_its_place_back() {
    let endpoints = Endpoints::that_answer(true);
    let (relay, state) = far("refused", 1, &endpoints).await;
    for statement in [
        "CREATE FUNCTION refuse() RETURNS trigger LANGUAGE plpgsql AS 'BEGIN RAISE EXCEPTION ''made up''; END'",
        "CREATE TRIGGER refuses BEFORE UPDATE ON webhook_deliveries FOR EACH ROW \
         WHEN (NEW.team = 'team_w0' AND NEW.status = 'succeeded') EXECUTE FUNCTION refuse()",
        "UPDATE webhook_endpoints SET url = 'not an address' WHERE team = 'team_w1'",
    ] {
        run(&relay.url, statement).await;
    }
    assert_eq!(send(&state).await, Ok(DeliveryPass { sent: 8, retrying: 1, gave_up: 0, let_go: 1 }));
    assert_eq!((endpoints.asked().len(), state.database.loop_places.free()), (9, 2));
    run(
        &relay.url,
        "UPDATE webhook_endpoints SET url = 'https://hooks.example.com/1' WHERE team = 'team_w1'",
    )
    .await;
    let stands = standing(&state, 10).await;
    let unread = "Weft could not read this webhook".to_owned();
    let of_the_two =
        [(WebhookDeliveryStatus::Delivering, 1, None), (WebhookDeliveryStatus::Failed, 1, Some(unread))];
    assert_eq!(stands[..2], of_the_two);
    assert_eq!(stands[2..], vec![(WebhookDeliveryStatus::Succeeded, 1, None); 8]);
}

/// A control plane with everything in memory whose clock the test moves, and `endpoints`.
fn near(endpoints: &Arc<Endpoints>) -> (tests::State, Arc<ManualClock>) {
    let (mut state, clock) = (tests::state(), Arc::new(ManualClock::at(NOW)));
    (state.clock, state.webhook_sending.poster) = (clock.clone(), endpoints.clone());
    (state, clock)
}

#[tokio::test(start_paused = true)]
async fn an_endpoint_that_never_answers_has_its_ten_seconds_and_holds_up_no_other() {
    let endpoints = Endpoints::that_answer(true);
    let (state, _) = near(&endpoints);
    let mut teams = ["quick"; PER_PASS];
    teams[0] = "silent";
    due(&state, &teams, 1).await;
    let began = Instant::now();
    let sending = tokio::spawn({
        let state = state.clone();
        async move { send(&state).await }
    });
    tokio::time::sleep(WEBHOOK_POST_WITHIN / 10).await;
    let stands = standing(&state, PER_PASS).await;
    assert_eq!(stands[0], (WebhookDeliveryStatus::Delivering, 1, None));
    assert_eq!(stands[1..], vec![(WebhookDeliveryStatus::Succeeded, 1, None); 19]);
    let all = DeliveryPass { sent: 19, retrying: 1, gave_up: 0, let_go: 0 };
    assert_eq!((sending.await.unwrap(), began.elapsed()), (Ok(all), WEBHOOK_POST_WITHIN));
}

/// Both places the loops share, as other loops may have them.
async fn both(places: &Places) -> [Option<SemaphorePermit<'_>>; 2] {
    [places.place().await, places.place().await]
}

/// Thirty seconds before its webhook is read, and thirty before its end is kept.
#[tokio::test]
async fn a_delivery_that_waits_for_a_place_is_claimed_by_nobody_else_and_its_end_is_kept() {
    let endpoints = Endpoints::that_answer(false);
    let (state, clock) = near(&endpoints);
    due(&state, &["quick"], 1).await;
    let places = state.database.loop_places.clone();
    let claimed = state.hooks().claim().await.unwrap().remove(0);
    let waits = async || {
        tokio::time::sleep(AWAY).await;
        clock.advance(Duration::from_secs(30));
        assert_eq!(state.hooks().claim().await, Ok(Vec::new()), "another control plane finds nothing due");
    };
    let held = both(&places).await;
    let sending = tokio::spawn(deliver(state.clone(), claimed));
    waits().await;
    assert_eq!(endpoints.asked(), []);
    drop(held);
    endpoints.until_asked(1).await;
    let held = both(&places).await;
    endpoints.answer();
    waits().await;
    assert_eq!(standing(&state, 1).await, [(WebhookDeliveryStatus::Delivering, 1, None)]);
    drop(held);
    assert_eq!(sending.await.unwrap(), sent(1));
    assert_eq!(standing(&state, 1).await, [(WebhookDeliveryStatus::Succeeded, 1, None)]);
    assert_eq!(endpoints.asked().len(), 1);
}

/// `OnePostAtOnce` of `specs/tla/WebhookLease.tla`: `WebhookLeaseMC.must-fail-late.cfg` POSTs all the same, and
/// `WebhookLeaseMC.must-fail-to-the-last.cfg` with exactly a POST's time left.
#[tokio::test]
async fn a_delivery_whose_lease_may_run_out_before_a_post_does_is_left_for_the_next_claim() {
    let instant = Duration::from_millis(1);
    let to_the_last = WEBHOOK_LEASE - WEBHOOK_POST_WITHIN;
    for (waited, comes_to) in [(to_the_last - instant, sent(1)), (to_the_last, DeliveryPass::LET_GO)] {
        let endpoints = Endpoints::that_answer(true);
        let (state, clock) = near(&endpoints);
        due(&state, &["quick"], 1).await;
        let places = state.database.loop_places.clone();
        let claimed = state.hooks().claim().await.unwrap().remove(0);
        let held = both(&places).await;
        let sending = tokio::spawn(deliver(state.clone(), claimed));
        tokio::time::sleep(AWAY).await;
        clock.advance(waited);
        drop(held);
        assert_eq!(sending.await.unwrap(), comes_to, "after {waited:?}");
        assert_eq!(endpoints.asked().len(), comes_to.sent);
        if comes_to.let_go == 1 {
            assert_eq!(standing(&state, 1).await, [(WebhookDeliveryStatus::Delivering, 1, None)]);
            assert_eq!(send(&state).await, Ok(DeliveryPass::default()), "not before its lease is up");
            clock.advance(WEBHOOK_POST_WITHIN);
            assert_eq!(send(&state).await, Ok(sent(1)));
            assert_eq!(standing(&state, 1).await, [(WebhookDeliveryStatus::Succeeded, 2, None)]);
        }
    }
}
