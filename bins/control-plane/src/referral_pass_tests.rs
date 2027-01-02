//! How long the pass gives each referral, what it says of those it could not see to, and that its loop goes on. Whom it
//! credits is `specs/features/referrals.feature`.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use tokio::time::Instant;
use tracing::Level;
use weft_adapter_fakes::{FakeStripe, ManualClock, PLAN_PRICE, RecordingAnalytics, RecordingControlPlaneLog};
use weft_domain::{GitHubLogin, Outside, Property, TeamBilling, TeamId};
use weft_ports::{BillingError, BillingProvider, Clock};
use weft_testkit::billing_store::save;

use super::*;
use crate::http::tests::state;
use crate::posthog_logs::send_on;
use crate::state::InMemory;
use crate::telemetry::subscriber;

const DAY: Duration = Duration::from_secs(24 * 60 * 60);

/// A control plane that bills, where octocat referred others.
struct World {
    state: AppState<InMemory>,
    stripe: Arc<FakeStripe>,
    clock: Arc<ManualClock>,
    heard: RecordingAnalytics,
    code: String,
}

impl World {
    async fn new() -> Self {
        let (stripe, heard) = (Arc::new(FakeStripe::default()), RecordingAnalytics::default());
        let secret = "whsec_a_made_up_secret_for_tests_0";
        let mut state = state().with_stripe(stripe.clone(), secret, PLAN_PRICE).with_analytics(heard.clone());
        let clock = Arc::new(ManualClock::at(1_000));
        state.clock = clock.clone();
        let code = state.referrals().ensure_code(&login("octocat")).await.unwrap().code;
        Self { state, stripe, clock, heard, code }
    }

    /// `friend` signed up with octocat's code: their team.
    async fn signed_up(&self, friend: &str) -> TeamId {
        self.clock.advance(Duration::from_secs(1));
        let friend = login(friend);
        let team = TeamId::own(&friend);
        self.state.referrals().attribute(Some(&self.code), &friend, &team).await.unwrap().unwrap();
        team
    }

    /// `friend` signed up with octocat's code and paid $5, of which no event arrived: their customer at Stripe.
    async fn paid(&self, friend: &str) -> String {
        let team = self.signed_up(friend).await;
        let customer = self.stripe.make_customer(&team, None).await.unwrap();
        self.stripe.paid_invoice(&customer, None, 500, self.clock.now());
        save(
            &*self.state.billing,
            &TeamBilling { customer: Some(customer.clone()), ..TeamBilling::new(team) },
        )
        .await;
        customer
    }

    /// What the log says of a pass.
    async fn said(&self) -> Vec<String> {
        let (subscriber, _events, switch) = subscriber();
        let kept = switch.on(Level::WARN).unwrap();
        let here = weft_testkit::heard_while_kept(subscriber);
        pass(&self.state).await;
        // The last holds on the lines: `send_on` ends once they are sent.
        drop((here, switch));
        let log = RecordingControlPlaneLog::default();
        send_on(kept, log.clone()).await;
        log.sent().iter().map(|line| format!("{} {:?}", line.message(), line.fields())).collect()
    }
}

fn login(name: &str) -> GitHubLogin {
    GitHubLogin::parse(name).unwrap()
}

#[tokio::test(start_paused = true)]
async fn a_referral_stripe_never_answers_about_has_its_time_and_the_next_is_credited() {
    let world = World::new().await;
    let silent = world.paid("hubot").await;
    world.paid("monalisa").await;
    world.stripe.never_answers_about(&silent);
    let began = Instant::now();
    pass(&world.state).await;
    assert_eq!(world.stripe.credited().len(), 1, "monalisa's");
    let took = began.elapsed();
    assert!(took >= STRIPE_EVENT_WITHIN && took < STRIPE_EVENT_WITHIN * 2, "{took:?}");
    // `Bounded` in the model: far below the day after which Stripe may forget a key.
    assert!(STRIPE_EVENT_WITHIN * 100 < DAY, "{STRIPE_EVENT_WITHIN:?}");
}

#[tokio::test]
async fn a_credit_is_told_as_the_events_is() {
    let world = World::new().await;
    world.paid("hubot").await;
    pass(&world.state).await;
    // Sent on the side.
    for _ in 0..50 {
        tokio::task::yield_now().await;
    }
    let events = world.heard.captured();
    let told: Vec<_> = events.iter().filter(|event| event.event == "referral_credit_awarded").collect();
    let [told] = told.as_slice() else { panic!("not one: {events:?}") };
    let known_by = |name: &str| world.state.analytics_id(&TeamId::own(&login(name)));
    let made = world.stripe.balance_credits().into_values().next().unwrap();
    let properties = [
        ("app", "weft".into()),
        ("environment", "production".into()),
        ("product", "weft".into()),
        ("release", Property::release(weft_contracts::release())),
        ("referred_team", known_by("hubot").into()),
        ("amount_cents", "500".into()),
        ("stripe_balance_tx", Property::outside(Outside::StripePayment, made)),
    ];
    let properties: BTreeMap<_, _> = properties.map(|(name, value)| (name.to_owned(), value)).into();
    assert_eq!((&told.distinct_id, &told.properties), (&known_by("octocat").to_string(), &properties));
}

#[tokio::test(start_paused = true)]
async fn the_log_has_a_line_for_each_reason_and_none_of_stripes_words() {
    let world = World::new().await;
    let customers = [world.paid("hubot").await, world.paid("monalisa").await, world.paid("defunkt").await];
    world.stripe.never_answers_about(&customers[1]);
    world.stripe.invoices_fail(Some(BillingError::Refused("rk_live_madeup may not read cus_madeup".into())));
    let lines = world.said().await;
    let [refused, late] = lines.as_slice() else { panic!("not one for each reason: {lines:#?}") };
    for said in
        ["2 of the referrals", "again in a day", "Stripe refused", "Read on Invoices and on Customers"]
    {
        assert!(refused.contains(said), "no `{said}` in: {refused}");
    }
    for said in ["1 of the referrals", "again in a day", "it took too long"] {
        assert!(late.contains(said), "no `{said}` in: {late}");
    }
    assert!(!late.contains("Invoices"), "{late}");
    for word in ["madeup", "cus_", "hubot", "monalisa", "defunkt", "octocat"] {
        assert!(!refused.contains(word) && !late.contains(word), "`{word}` in: {lines:#?}");
    }
}

/// One that ends stops the control plane.
#[tokio::test(start_paused = true)]
async fn the_loop_goes_on_whatever_is_answered_and_asks_again_in_a_day() {
    let world = World::new().await;
    let silent = world.paid("hubot").await;
    world.paid("monalisa").await;
    world.paid("defunkt").await;
    let unread = TeamId::own(&login("defunkt"));
    world.stripe.never_answers_about(&silent);
    world.stripe.invoices_fail(Some(BillingError::Unreachable("a test has it fail".into())));
    world.state.billing.fail(&unread, true);
    let running = tokio::spawn(run(world.state.clone()));
    tokio::time::sleep(STRIPE_EVENT_WITHIN * 2).await;
    assert!(!running.is_finished());
    assert_eq!(world.stripe.credited(), []);
    world.stripe.invoices_fail(None);
    world.state.billing.fail(&unread, false);
    tokio::time::sleep(EVERY * 4).await;
    assert_eq!(world.stripe.credited(), [], "asked about twice in a day");
    world.clock.advance(DAY);
    tokio::time::sleep(STRIPE_EVENT_WITHIN * 2).await;
    assert_eq!(world.stripe.credited().len(), 2, "monalisa's and defunkt's");
    assert!(!running.is_finished());
    running.abort();
}

/// `must-fail-memory` in `specs/tla/ReferralPass.tla`: each start began at the oldest again.
#[tokio::test(start_paused = true)]
async fn one_that_starts_again_goes_on_with_those_not_yet_asked_about() {
    let world = World::new().await;
    for n in 0..10 {
        world.signed_up(&format!("friend{n}")).await;
    }
    world.paid("hubot").await;
    for credits in [0, 1] {
        let running = tokio::spawn(run(world.state.clone()));
        tokio::time::sleep(EVERY + Duration::from_secs(1)).await;
        assert_eq!(world.stripe.credited().len(), credits, "the newest is hubot's");
        running.abort();
    }
}

#[tokio::test(start_paused = true)]
async fn when_none_can_be_taken_nobody_is_asked_about_and_the_next_pass_tries_again() {
    let world = World::new().await;
    world.paid("hubot").await;
    world.state.referrals.takes_fail(true);
    let lines = world.said().await;
    let [line] = lines.as_slice() else { panic!("not one: {lines:#?}") };
    assert!(line.contains("were not taken, and nobody was asked about"), "{line}");
    assert_eq!(world.stripe.credited(), []);
    world.state.referrals.takes_fail(false);
    pass(&world.state).await;
    assert_eq!(world.stripe.credited().len(), 1, "hubot's");
}
