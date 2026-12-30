//! When Stripe's endpoints are read and written, that nothing waits for it, and that no word of Stripe's reaches the log. What the
//! log says of each finding is `specs/features/billing.feature`.

use std::collections::BTreeSet;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use axum::body::Body;
use axum::http::{Request, StatusCode};
use tower::ServiceExt;
use weft_adapter_fakes::{FakeStripe, PLAN_PRICE};
use weft_adapter_fetch::HttpProbe;
use weft_ports::BillingEndpoint;
use weft_testkit::time_that_ran::Limit;

use super::*;
use crate::http::tests::state;
use crate::loops::Loops;
use crate::state::InMemory;

type Listed = Result<Vec<BillingEndpoint>, BillingEventsError>;

/// Stripe's endpoints: what a read answers with, or nothing ever, what a write does, and how often each was asked for.
struct Stand {
    listed: Option<Listed>,
    written: Result<(), BillingEventsError>,
    asked: AtomicUsize,
    writes: AtomicUsize,
}

impl BillingEvents for Stand {
    async fn endpoints(&self) -> Listed {
        self.asked.fetch_add(1, Ordering::SeqCst);
        match &self.listed {
            Some(listed) => listed.clone(),
            None => std::future::pending().await,
        }
    }

    async fn set_events(
        &self,
        id: &str,
        events: &BTreeSet<String>,
    ) -> Result<BillingEndpoint, BillingEventsError> {
        self.writes.fetch_add(1, Ordering::SeqCst);
        self.written.clone()?;
        Ok(BillingEndpoint { id: id.to_owned(), events: events.clone(), ..lacking() })
    }
}

/// Weft's endpoint, which sends nothing Weft acts on: a check writes to it.
fn lacking() -> BillingEndpoint {
    BillingEndpoint {
        id: "we_1".to_owned(),
        url: format!("{}/v1/webhooks/stripe", state().public_url),
        enabled: true,
        events: BTreeSet::from(["charge.failed".to_owned()]),
    }
}

/// A control plane that bills, and whose endpoints are a stand-in's: a read answers `listed`, and a write `written`.
fn billing(
    listed: Option<Listed>,
    written: Result<(), BillingEventsError>,
) -> (AppState<InMemory>, Arc<Stand>) {
    let stand = Arc::new(Stand { listed, written, asked: AtomicUsize::new(0), writes: AtomicUsize::new(0) });
    let secret = "whsec_a_made_up_secret_for_tests_0";
    let mut state = state().with_stripe(Arc::new(FakeStripe::default()), secret, PLAN_PRICE);
    state.stripe.as_mut().unwrap().endpoints = stand.clone();
    (state, stand)
}

/// Every way Stripe does not do what it is asked, each holding `said`, and the two refusals of a key among them.
fn refusals(said: &str) -> [BillingEventsError; 4] {
    [
        BillingEventsError::NotAllowed,
        BillingEventsError::Refused(said.to_owned()),
        BillingEventsError::NotFound(said.to_owned()),
        BillingEventsError::Unreachable(said.to_owned()),
    ]
}

#[tokio::test(start_paused = true)]
async fn asks_as_it_starts_and_a_day_later_or_ten_minutes_after_it_may_have_written() {
    let second = Duration::from_secs(1);
    let mut cases = vec![(Ok(Vec::new()), Ok(()), EVERY), (Ok(vec![lacking()]), Ok(()), AFTER_A_WRITE)];
    for error in refusals("no") {
        let unknown = matches!(error, BillingEventsError::Unreachable(_));
        cases.push((Err(error.clone()), Ok(()), EVERY));
        cases.push((Ok(vec![lacking()]), Err(error), if unknown { AFTER_A_WRITE } else { EVERY }));
    }
    for (listed, written, every) in cases {
        for (time, times) in [(second, 1), (every - second, 1), (every + second, 2), (every * 2 + second, 3)]
        {
            let (state, stand) = billing(Some(listed.clone()), written.clone());
            let ended = tokio::time::timeout(time, run(state)).await;
            assert!(ended.is_err(), "the loop ended by itself, which stops the control plane");
            let asked = stand.asked.load(Ordering::SeqCst);
            assert_eq!(asked, times, "{listed:?}, then {written:?}, within {time:?}");
        }
    }
}

#[tokio::test]
async fn nothing_is_asked_or_said_on_a_control_plane_that_does_not_bill() {
    let (mut state, stand) = billing(Some(Ok(vec![lacking()])), Ok(()));
    assert!(pass(&state).await.is_some());
    state.stripe = None;
    assert_eq!(pass(&state).await, None);
    assert_eq!((stand.asked.load(Ordering::SeqCst), stand.writes.load(Ordering::SeqCst)), (1, 1));
}

/// Stripe's answer to a key it does not know shows how the key begins and ends.
#[tokio::test]
async fn no_part_of_the_key_reaches_the_log() {
    for error in refusals("Invalid API Key provided: rk_live_madeup****9x7Q") {
        let read = pass(&billing(Some(Err(error.clone())), Ok(())).0).await.unwrap().line.unwrap_err();
        assert!(read.starts_with("could not check which events Stripe sends"), "{read}");
        let (state, stand) = billing(Some(Ok(vec![lacking()])), Err(error));
        let written = pass(&state).await.unwrap().line.unwrap_err();
        assert_eq!(stand.writes.load(Ordering::SeqCst), 1);
        assert!(written.contains("invoice.paid, which Weft acts on"), "{written}");
        for part in ["rk_live", "madeup", "9x7Q", "Invalid API Key"] {
            assert!(!read.contains(part) && !written.contains(part), "{part} in: {read}\n{written}");
        }
    }
}

#[tokio::test]
async fn the_api_answers_while_stripe_never_does() {
    let (state, stand) = billing(None, Ok(()));
    let mut loops = Loops::of(&state, HttpProbe::new().unwrap());
    let asked = async {
        while stand.asked.load(Ordering::SeqCst) == 0 {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    };
    Limit::of(Duration::from_secs(10)).wait_for(asked).await.expect("the check never began");
    let request = Request::get("/healthz").body(Body::empty()).unwrap();
    let answer = Limit::of(Duration::from_secs(10)).wait_for(crate::router(state).oneshot(request)).await;
    assert_eq!(answer.expect("the API waits for Stripe").unwrap().status(), StatusCode::OK);
    // ast-grep-ignore: test-limit-counts-a-halt (a real time, in which none may end)
    let ended = tokio::time::timeout(Duration::from_millis(50), loops.first_ended()).await;
    assert!(ended.is_err(), "{ended:?}");
}
