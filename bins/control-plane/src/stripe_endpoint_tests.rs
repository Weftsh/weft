//! When Stripe's endpoints are read, that nothing waits for it, and that no word of Stripe's reaches the log. What the
//! log says of each finding is `specs/features/billing.feature`.

use std::collections::BTreeSet;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use axum::body::Body;
use axum::http::{Request, StatusCode};
use tower::ServiceExt;
use weft_adapter_fakes::{FakeStripe, PLAN_PRICE};
use weft_adapter_fetch::HttpProbe;

use super::*;
use crate::http::tests::state;
use crate::loops::Loops;
use crate::state::InMemory;

/// Stripe's list of endpoints: what it answers with, or nothing ever, and how often it was asked.
struct Stand {
    answer: Option<Result<Vec<BillingEndpoint>, BillingEventsError>>,
    asked: AtomicUsize,
}

impl BillingEvents for Stand {
    async fn endpoints(&self) -> Result<Vec<BillingEndpoint>, BillingEventsError> {
        self.asked.fetch_add(1, Ordering::SeqCst);
        match &self.answer {
            Some(answer) => answer.clone(),
            None => std::future::pending().await,
        }
    }

    async fn set_events(&self, _: &str, _: &BTreeSet<String>) -> Result<BillingEndpoint, BillingEventsError> {
        panic!("the check changes nothing at Stripe")
    }
}

/// A control plane that bills, and whose list of endpoints comes from a stand-in that answers `answer`.
fn billing(
    answer: Option<Result<Vec<BillingEndpoint>, BillingEventsError>>,
) -> (AppState<InMemory>, Arc<Stand>) {
    let stand = Arc::new(Stand { answer, asked: AtomicUsize::new(0) });
    let secret = "whsec_a_made_up_secret_for_tests_0";
    let mut state = state().with_stripe(Arc::new(FakeStripe::default()), secret, PLAN_PRICE);
    state.stripe.as_mut().unwrap().endpoints = stand.clone();
    (state, stand)
}

#[tokio::test(start_paused = true)]
async fn asks_as_it_starts_and_a_day_later_whatever_stripe_answered() {
    let second = Duration::from_secs(1);
    let answers = [
        Ok(Vec::new()),
        Err(BillingEventsError::NotAllowed),
        Err(BillingEventsError::Refused("no".to_owned())),
        Err(BillingEventsError::NotFound("it".to_owned())),
        Err(BillingEventsError::Unreachable("timeout".to_owned())),
    ];
    for answer in answers {
        for (time, times) in [(second, 1), (EVERY - second, 1), (EVERY + second, 2), (EVERY * 2 + second, 3)]
        {
            let (state, stand) = billing(Some(answer.clone()));
            let ended = tokio::time::timeout(time, run(state)).await;
            assert!(ended.is_err(), "the loop ended by itself, which stops the control plane");
            assert_eq!(stand.asked.load(Ordering::SeqCst), times, "{answer:?} within {time:?}");
        }
    }
}

#[tokio::test]
async fn nothing_is_asked_or_said_on_a_control_plane_that_does_not_bill() {
    let (mut state, stand) = billing(Some(Ok(Vec::new())));
    assert!(pass(&state).await.is_some());
    state.stripe = None;
    assert_eq!(pass(&state).await, None);
    assert_eq!(stand.asked.load(Ordering::SeqCst), 1);
}

/// Stripe's answer to a key it does not know shows how the key begins and ends.
#[tokio::test]
async fn no_part_of_the_key_reaches_the_log() {
    let shown = "Invalid API Key provided: rk_live_madeup****9x7Q".to_owned();
    for error in [
        BillingEventsError::Refused(shown.clone()),
        BillingEventsError::NotFound(shown.clone()),
        BillingEventsError::Unreachable(shown),
        BillingEventsError::NotAllowed,
    ] {
        let line = pass(&billing(Some(Err(error))).0).await.unwrap();
        assert!(line.starts_with("could not check which events Stripe sends"), "{line}");
        for part in ["rk_live", "madeup", "9x7Q", "Invalid API Key"] {
            assert!(!line.contains(part), "{part} in: {line}");
        }
    }
}

#[tokio::test]
async fn the_api_answers_while_stripe_never_does() {
    let (state, stand) = billing(None);
    let mut loops = Loops::of(&state, HttpProbe::new().unwrap());
    let asked = async {
        while stand.asked.load(Ordering::SeqCst) == 0 {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    };
    tokio::time::timeout(Duration::from_secs(10), asked).await.expect("the check never began");
    let request = Request::get("/healthz").body(Body::empty()).unwrap();
    let answer = tokio::time::timeout(Duration::from_secs(10), crate::router(state).oneshot(request)).await;
    assert_eq!(answer.expect("the API waits for Stripe").unwrap().status(), StatusCode::OK);
    let ended = tokio::time::timeout(Duration::from_millis(50), loops.first_ended()).await;
    assert!(ended.is_err(), "{ended:?}");
}
