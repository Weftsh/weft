//! What analytics is told as a team's plan starts or lapses (decision 0028): the plan's price and what it is for, from
//! each of the four places that find it moved.

use std::collections::BTreeMap;
use std::sync::Arc;

use axum::Router;
use axum::http::{Method, StatusCode};
use serde_json::json;
use tracing::Level;
use weft_adapter_fakes::{FakeStripe, PLAN_PRICE, RecordingAnalytics, RecordingControlPlaneLog};
use weft_application::PlanError;
use weft_domain::{Captured, Discount, Property, TeamBilling, TeamId, Timestamp};

use super::super::router;
use super::super::tests::{State, agent, authed, state};
use super::tests::{SECRET, event, told};
use crate::plan_moved::about;
use crate::posthog_logs::send_on;
use crate::telemetry::subscriber;

/// A control plane that bills and is heard, `servers` of its team's connected, and the team's checkout paid at Stripe
/// with no word of it yet.
struct Paid {
    state: State,
    app: Router,
    stripe: Arc<FakeStripe>,
    heard: RecordingAnalytics,
    session: String,
    subscription: String,
}

async fn paid_at_stripe(servers: u64) -> Paid {
    let (stripe, heard) = (Arc::new(FakeStripe::default()), RecordingAnalytics::default());
    let state = state().with_stripe(stripe.clone(), SECRET, PLAN_PRICE).with_analytics(heard.clone());
    let app = router(state.clone());
    for n in 1..=servers {
        let claimed = agent(&app, "/v1/agent/claim", json!({"server": format!("srv_{n}")})).await;
        assert_eq!(claimed.0, StatusCode::OK, "{}", claimed.1);
    }
    let (status, link) = authed(&app, Method::POST, "/v1/billing/checkout", None).await;
    assert_eq!(status, StatusCode::OK, "{link}");
    let session = stripe.sessions_for(&TeamId::first()).remove(0).id;
    stripe.pay(&session);
    let subscription = stripe.subscriptions_for(&TeamId::first()).remove(0).id;
    Paid { state, app, stripe, heard, session, subscription }
}

impl Paid {
    async fn told_of_the_checkout(&self) {
        let body = event("checkout.session.completed", "checkout.session", &self.session);
        told(&self.state, &self.app, &body).await;
    }

    async fn told_it_ended(&self) {
        self.stripe.set_status(&self.subscription, "canceled");
        let body = event("customer.subscription.deleted", "subscription", &self.subscription);
        told(&self.state, &self.app, &body).await;
    }

    /// The plan's events so far, once what was left on the side is done.
    async fn moves(&self) -> Vec<Captured> {
        for _ in 0..50 {
            tokio::task::yield_now().await;
        }
        self.heard.captured().into_iter().filter(|e| e.event.starts_with("plan_")).collect()
    }

    async fn only_move(&self) -> Captured {
        let mut moves = self.moves().await;
        assert_eq!(moves.len(), 1, "{moves:?}");
        moves.remove(0)
    }
}

fn properties(
    servers: impl Into<Property>,
    monthly_usd: &'static str,
    discounted: &'static str,
) -> BTreeMap<String, Property> {
    [
        ("app", "weft".into()),
        ("currency", "USD".into()),
        ("discounted", discounted.into()),
        ("environment", "production".into()),
        ("interval", "month".into()),
        ("monthly_usd", monthly_usd.into()),
        ("product", "weft".into()),
        ("release", Property::release(weft_contracts::release())),
        ("servers", servers.into()),
    ]
    .map(|(name, value)| (name.to_owned(), value))
    .into()
}

fn eighty_percent_off(ends_at: Option<Timestamp>) -> Discount {
    Discount {
        name: Some("Early 25".to_owned()),
        percent_off: Some(8_000),
        amount_off: None,
        currency: None,
        duration: "forever".to_owned(),
        duration_in_months: None,
        ends_at,
    }
}

/// All an event carries is compared, so one that also held a login, an address or an id of Stripe's fails here.
#[tokio::test]
async fn a_plan_that_starts_says_its_price_for_the_teams_servers_and_names_only_the_team() {
    for (servers, monthly_usd) in [(0, "5.00"), (2, "5.00"), (10, "29.00")] {
        let paid = paid_at_stripe(servers).await;
        paid.told_of_the_checkout().await;
        let started = paid.only_move().await;
        assert_eq!(
            (started.event.as_str(), started.distinct_id.as_str()),
            ("plan_started", paid.state.analytics_id(&TeamId::first()).to_string().as_str())
        );
        assert_eq!(started.properties, properties(servers, monthly_usd, "false"));
        assert_eq!(started.numbers, BTreeMap::new());
    }
}

#[tokio::test]
async fn a_running_discount_is_said_as_the_plan_starts_and_as_it_lapses_beside_the_price_before_it() {
    let paid = paid_at_stripe(10).await;
    paid.stripe.set_discounts(&paid.subscription, vec![eighty_percent_off(None)]);
    paid.told_of_the_checkout().await;
    paid.told_it_ended().await;
    let moves = paid.moves().await;
    let said: Vec<_> = moves.iter().map(|e| (e.event.as_str(), e.properties.clone())).collect();
    let discounted = properties("10", "29.00", "true");
    assert_eq!(said, [("plan_started", discounted.clone()), ("plan_lapsed", discounted)]);
}

#[tokio::test]
async fn a_discount_that_is_over_is_not_said() {
    let paid = paid_at_stripe(2).await;
    let over = eighty_percent_off(Some(Timestamp::from_millis(1)));
    paid.stripe.set_discounts(&paid.subscription, vec![over]);
    paid.told_of_the_checkout().await;
    assert_eq!(paid.only_move().await.properties, properties("2", "5.00", "false"));
}

#[tokio::test]
async fn a_checkout_found_paid_and_a_plan_read_as_ended_say_the_same() {
    let paid = paid_at_stripe(2).await;
    let (status, found) = authed(&paid.app, Method::POST, "/v1/billing/checkout", None).await;
    assert_eq!((status, &found["on"]), (StatusCode::OK, &json!(true)), "{found}");
    let started = paid.only_move().await;
    assert_eq!(
        (started.event.as_str(), started.properties),
        ("plan_started", properties("2", "5.00", "false"))
    );

    paid.stripe.set_status(&paid.subscription, "canceled");
    authed(&paid.app, Method::GET, "/v1/billing", None).await;
    let lapsed = paid.moves().await.remove(1);
    assert_eq!((lapsed.event.as_str(), lapsed.properties), ("plan_lapsed", properties("2", "5.00", "false")));
}

#[tokio::test(start_paused = true)]
async fn the_half_minute_pass_says_the_same_of_a_plan_it_finds_ended() {
    let paid = paid_at_stripe(2).await;
    paid.stripe.set_period_end(&paid.subscription, Timestamp::from_millis(1));
    paid.told_of_the_checkout().await;
    paid.stripe.set_status(&paid.subscription, "canceled");
    let passes = tokio::spawn(crate::billing::run(paid.state.clone()));
    tokio::time::sleep(crate::autoscaler::EVERY * 2).await;
    passes.abort();
    let lapsed = paid.moves().await.remove(1);
    assert_eq!((lapsed.event.as_str(), lapsed.properties), ("plan_lapsed", properties("2", "5.00", "false")));
}

/// The event is worth sending without them: that a plan started is what it is for.
#[tokio::test]
async fn what_could_not_be_read_is_left_out_and_logged_and_the_rest_is_said() {
    let (team, now) = (TeamId::first(), Timestamp::from_millis(1_000));
    let down = || PlanError::Unavailable("a test has it fail".to_owned());
    let mut billing = TeamBilling::new(team.clone());
    billing.discounts = vec![eighty_percent_off(None)];
    let only = |names: &[&str]| {
        let mut all = properties("10", "29.00", "true");
        all.retain(|name, _| names.contains(&name.as_str()));
        all
    };
    let (subscriber, _events, switch) = subscriber();
    let kept = switch.on(Level::WARN).unwrap();
    weft_testkit::heard_by(subscriber, || {
        let counted = about(&team, Ok(10), Err(down()), now);
        assert_eq!(counted, only(&["currency", "interval", "servers", "monthly_usd"]));
        let read = about(&team, Err(down()), Ok(billing), now);
        assert_eq!(read, only(&["currency", "interval", "discounted"]));
    });
    // The last hold on the lines: `send_on` ends once they are sent.
    drop(switch);
    let log = RecordingControlPlaneLog::default();
    send_on(kept, log.clone()).await;
    let logged: Vec<_> = log.sent().iter().map(|line| line.message().to_owned()).collect();
    let expected = [
        "a plan's event does not say whether it is discounted",
        "a plan's event does not say its servers and price",
    ];
    assert_eq!(logged, expected);
}
