//! `billing.feature`: the hosted plan (decision 0087) against the real control plane and CLI, with Stripe in memory
//! and its webhook's events signed as Stripe signs them.

use std::sync::Arc;
use std::time::Duration;

use cucumber::{given, then, when};
use weft_adapter_crypto::HmacSha256;
use weft_adapter_fakes::FakeStripe;
use weft_application::Rereads;
use weft_domain::TeamId;
use weft_ports::{BillingStore, CheckoutState, Clock, MessageAuth};

use super::https::ANSWERED_WITHIN;
use super::projects::{start_control_plane, weft};
use super::time_that_ran::answered;
use crate::world::{TOKEN, Weft};

/// The secret the scenario's Stripe signs its webhook's events with: made up, as Stripe's look.
pub(super) const SECRET: &str = "whsec_features_features_features_00";

#[given("the control plane bills through Stripe")]
async fn the_control_plane_bills(world: &mut Weft) {
    world.stripe = Some(Arc::new(FakeStripe::default()));
    start_control_plane(world, false, false).await;
}

pub(super) fn stripe(world: &Weft) -> Arc<FakeStripe> {
    Arc::clone(world.stripe.as_ref().expect("the control plane does not bill"))
}

/// Delivers `body` to the webhook, signed with `secret` at the control plane's own second: what the control plane
/// answered. What the event was sent for is done after, as the control plane's loop does it, unless another change to
/// the plan is under way.
pub(super) async fn deliver(world: &mut Weft, body: String, secret: &str) -> u16 {
    let now = world.clock.as_ref().expect("the control plane is not running").now().as_millis() / 1000;
    let tag: String = HmacSha256::new(secret)
        .sign(format!("{now}.{body}").as_bytes())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    let url = format!("{}/v1/webhooks/stripe", world.api.clone().expect("the control plane is not running"));
    let answer = tokio::task::spawn_blocking(move || {
        let sent = answered(ANSWERED_WITHIN, move || {
            let agent: ureq::Agent = ureq::Agent::config_builder().http_status_as_error(false).build().into();
            let signature = format!("t={now},v1={tag}");
            Ok(agent.post(&url).header("stripe-signature", &signature).send(&body)?.status().as_u16())
        });
        sent.expect("Stripe was not answered")
    })
    .await
    .unwrap();
    world.stripe_answer = Some(answer);
    if world.plan_changing.is_none() {
        handle_events(world).await;
    }
    answer
}

async fn handle_events(world: &Weft) {
    let state = world.control_plane.as_ref().expect("the control plane is not running");
    weft_control_plane::stripe_events::handle_due(state).await;
}

#[given("another change to the team's plan is under way")]
async fn another_change_is_under_way(world: &mut Weft) {
    let state = world.control_plane.as_ref().expect("the control plane is not running");
    let held = state.billing.lock_billing(&TeamId::first()).await.unwrap();
    world.plan_changing = Some(held);
}

#[when("that change is done")]
async fn that_change_is_done(world: &mut Weft) {
    drop(world.plan_changing.take().expect("no change is under way"));
    handle_events(world).await;
}

/// An event about `object` `id` as Stripe sends it, signed with `secret`: what the control plane answered.
async fn send(world: &mut Weft, kind: &str, (object, id): (&str, &str), status: &str, secret: &str) -> u16 {
    let event = serde_json::json!({"id": format!("evt_{kind}_{id}_{status}"), "type": kind,
        "data": {"object": {"id": id, "object": object, "status": status}}});
    deliver(world, event.to_string(), secret).await
}

/// The team's one subscription at Stripe.
fn subscription(world: &Weft) -> weft_ports::Subscription {
    let mut subscriptions = stripe(world).subscriptions_for(&TeamId::first());
    assert_eq!(subscriptions.len(), 1, "{subscriptions:?}");
    subscriptions.remove(0)
}

/// Pays the team's newest checkout session at Stripe, and Stripe's signed word of it arrives.
async fn pay(world: &mut Weft) {
    let session = stripe(world).sessions_for(&TeamId::first()).pop().expect("no checkout was made").id;
    stripe(world).pay(&session);
    let answer =
        send(world, "checkout.session.completed", ("checkout.session", &session), "complete", SECRET).await;
    assert_eq!(answer, 200);
}

#[given("the team is on a plan")]
async fn the_team_is_on_a_plan(world: &mut Weft) {
    let outcome = weft(world, "weft billing checkout", TOKEN).await;
    assert_eq!(outcome.code, 0, "{outcome:?}");
    pay(world).await;
}

#[when("the person pays at that link")]
async fn the_person_pays(world: &mut Weft) {
    pay(world).await;
}

#[then(regex = r#"^`weft billing` says "(.+)"$"#)]
async fn billing_says(world: &mut Weft, text: String) {
    let outcome = weft(world, "weft billing", TOKEN).await;
    assert_eq!(outcome.code, 0, "{outcome:?}");
    assert!(outcome.stdout.contains(&format!("Plan: {text}")), "{:?} in:\n{}", text, outcome.stdout);
}

#[then("it prints a Stripe Checkout link")]
fn it_prints_a_checkout_link(world: &mut Weft) {
    let out = &world.last().stdout;
    assert!(out.starts_with("Pay for the plan here: https://checkout.stripe.test/"), "{out}");
}

#[then("it prints the same Stripe Checkout link")]
fn it_prints_the_same_link(world: &mut Weft) {
    let [.., (_, before), (_, now)] = world.history.as_slice() else { panic!("asked once only") };
    assert!(now.stdout.starts_with("Pay for the plan here: "), "{}", now.stdout);
    assert_eq!(before.stdout, now.stdout);
}

#[then(regex = r#"^that checkout takes the promotion code "(.+)"$"#)]
fn that_checkout_takes_the_code(world: &mut Weft, code: String) {
    let session = stripe(world).sessions_for(&TeamId::first()).pop().expect("no checkout was made").id;
    let asked = stripe(world).asked_for(&session).expect("Stripe was asked for no such checkout");
    assert_eq!(asked.promo_code.as_deref(), Some(code.as_str()));
}

#[then("the link given before it can no longer be paid at")]
fn the_link_before_is_over(world: &mut Weft) {
    let sessions = stripe(world).sessions_for(&TeamId::first());
    let [before, now] = sessions.as_slice() else { panic!("not one link before it: {sessions:?}") };
    assert_eq!((before.state, now.state), (CheckoutState::Expired, CheckoutState::Open));
    assert_eq!(before.url, None);
}

#[then("Stripe holds one checkout session for the team")]
fn one_checkout_session(world: &mut Weft) {
    let sessions = stripe(world).sessions_for(&TeamId::first());
    let [one] = sessions.as_slice() else { panic!("not one: {sessions:?}") };
    assert_eq!(one.state, CheckoutState::Open, "it can still be paid at");
}

#[then("it prints a Stripe billing portal link")]
fn it_prints_a_portal_link(world: &mut Weft) {
    let out = &world.last().stdout;
    assert!(
        out.starts_with("Change the card, read invoices or cancel here: https://billing.stripe.test/"),
        "{out}"
    );
}

#[then(regex = r"^I can run `(.+)`$")]
async fn i_can_run(world: &mut Weft, command: String) {
    let outcome = weft(world, &command, TOKEN).await;
    assert_eq!(outcome.code, 0, "`{command}`: {outcome:?}");
}

#[then(regex = r"^`(weft [^`]+)` fails with exit code (\d+)$")]
async fn fails_with(world: &mut Weft, command: String, code: i32) {
    let outcome = weft(world, &command, TOKEN).await;
    assert_eq!(outcome.code, code, "`{command}`: {outcome:?}");
}

/// Each one's agent calls in, as an agent does once Weft is installed on its server.
#[given(regex = r"^(\d+) servers? (?:is|are) connected$")]
#[when(regex = r"^(\d+) more servers? (?:is|are) connected$")]
async fn servers_are_connected(world: &mut Weft, count: usize) {
    for _ in 0..count {
        let id = format!("srv_{}", world.other_servers.len() + 1);
        world.other_servers.push((id.clone(), 2048));
        let claimed = super::placement::ask_for_work(world, &id).await;
        assert_eq!(claimed.job, None, "there is nothing for it to build");
    }
}

/// The control plane's quantity pass, which runs every half minute.
#[when("half a minute passes")]
async fn half_a_minute_passes(world: &mut Weft) {
    world.clock.as_ref().expect("the control plane is not running").advance(Duration::from_secs(30));
    let state = world.control_plane.as_ref().expect("the control plane is not running");
    let plan = state.plan().expect("the control plane does not bill");
    for (team, set) in plan.pass(&mut Rereads::default()).await.unwrap() {
        assert!(set.is_ok(), "{team}: {set:?}");
    }
}

#[then(regex = r"^Stripe's subscription for the team has a quantity of (\d+)$")]
fn the_quantity_is(world: &mut Weft, quantity: u64) {
    assert_eq!(subscription(world).quantity, quantity);
}

#[when("Stripe cancels the team's subscription")]
async fn stripe_cancels(world: &mut Weft) {
    let id = subscription(world).id;
    stripe(world).set_status(&id, "canceled");
    assert_eq!(
        send(world, "customer.subscription.deleted", ("subscription", &id), "canceled", SECRET).await,
        200
    );
}

#[when("Stripe marks the team's subscription past due")]
async fn stripe_marks_past_due(world: &mut Weft) {
    let id = subscription(world).id;
    stripe(world).set_status(&id, "past_due");
    assert_eq!(
        send(world, "customer.subscription.updated", ("subscription", &id), "past_due", SECRET).await,
        200
    );
}

/// An event Stripe sent before the one that put the plan on, arriving after it: its body says `status`, and Stripe
/// itself says otherwise now.
#[when(regex = r#"^Stripe sends the "(\S+)" event from before the plan was paid$"#)]
async fn a_late_event(world: &mut Weft, status: String) {
    let id = subscription(world).id;
    send(world, "customer.subscription.updated", ("subscription", &id), &status, SECRET).await;
}

#[when("an event arrives signed with another secret")]
async fn signed_with_another_secret(world: &mut Weft) {
    let forged = ("subscription", "sub_forged");
    send(world, "customer.subscription.updated", forged, "active", "whsec_someone_else_entirely_000").await;
}

#[then(regex = r"^the control plane answers it (\d+)$")]
fn the_control_plane_answers(world: &mut Weft, status: u16) {
    assert_eq!(world.stripe_answer, Some(status));
}

fn coupon(percent: Option<u32>, amount: Option<u64>) -> weft_domain::Discount {
    weft_domain::Discount {
        name: None,
        percent_off: percent,
        amount_off: amount,
        currency: amount.map(|_| "usd".to_owned()),
        duration: "forever".to_owned(),
        duration_in_months: None,
        ends_at: None,
    }
}

/// Stripe puts a coupon on the team's subscription, as its dashboard or a promotion code would, and sends no event.
fn discount(world: &Weft, discounts: Vec<weft_domain::Discount>) {
    let id = subscription(world).id;
    stripe(world).set_discounts(&id, discounts);
}

#[when(regex = r"^Stripe discounts the team's subscription by (\d+)% off forever$")]
fn stripe_discounts_by_percent(world: &mut Weft, percent: u32) {
    discount(world, vec![coupon(Some(percent * 100), None)]);
}

#[when(regex = r"^Stripe discounts the team's subscription by \$(\d+)\.00 off forever$")]
fn stripe_discounts_by_amount(world: &mut Weft, dollars: u64) {
    discount(world, vec![coupon(None, Some(dollars * 100))]);
}

#[when("Stripe removes the discount from the team's subscription")]
fn stripe_removes_the_discount(world: &mut Weft) {
    discount(world, Vec::new());
}
