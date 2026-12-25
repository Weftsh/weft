//! `referrals.feature`: personal referral codes, signup attribution, and Stripe credits on the first paid
//! invoice (decision 0198), against the real control plane and CLI with Stripe in memory.

use std::sync::Arc;
use std::time::Duration;

use cucumber::{given, then, when};
use weft_adapter_fakes::{FakeStripe, PLAN_PRICE};
use weft_domain::billing::PlanStanding;
use weft_domain::{GitHubLogin, TeamBilling, TeamId};
use weft_ports::{BillingProvider, Clock, NewCheckout};

use super::billing::SECRET;
use super::projects::start_control_plane;
use crate::world::Weft;

/// Open sign-up and Stripe together: Stripe must be on the world before the control plane starts.
#[given("the control plane is running with GitHub sign-in, open to sign-up, billing through Stripe")]
async fn open_and_bills(world: &mut Weft) {
    world.stripe = Some(Arc::new(FakeStripe::default()));
    start_control_plane(world, true, true).await;
}

async fn referrals_cli(world: &mut Weft) -> crate::world::Outcome {
    let argv = ["weft", "referrals"].map(str::to_owned);
    let (api, dir) = (
        world.api.clone().expect("the control plane is not running"),
        world
            .config_dir
            .get_or_insert_with(|| weft_testkit::TempDir::new("features-cli-config"))
            .path()
            .display()
            .to_string(),
    );
    let outcome = tokio::task::spawn_blocking(move || {
        let (mut out, mut err) = (Vec::new(), Vec::new());
        let env = move |key: &str| match key {
            "WEFT_API_URL" => Some(api.clone()),
            "WEFT_CONFIG_DIR" => Some(dir.clone()),
            _ => None,
        };
        let code = weft_cli::run(argv, env, &mut std::io::empty(), &mut out, &mut err);
        crate::world::Outcome {
            code,
            stdout: String::from_utf8_lossy(&out).into(),
            stderr: String::from_utf8_lossy(&err).into(),
        }
    })
    .await
    .unwrap();
    world.history.push(("weft referrals".into(), outcome.clone()));
    world.last = Some(outcome.clone());
    outcome
}

fn code_from(stdout: &str) -> String {
    stdout
        .lines()
        .find_map(|line| line.strip_prefix("Code: ").map(str::to_owned))
        .expect("referrals output has no Code line")
}

#[when("I run `weft referrals` with their saved token")]
#[given("I have my referral code")]
async fn run_referrals(world: &mut Weft) {
    let outcome = referrals_cli(world).await;
    assert_eq!(outcome.code, 0, "{outcome:?}");
    world.referral_code = Some(code_from(&outcome.stdout));
}

#[then("it prints a referral link at weft.sh/r/")]
fn prints_link(world: &mut Weft) {
    let out = &world.last().stdout;
    assert!(out.contains("Link: https://weft.sh/r/"), "{out}");
}

#[then("it prints the same referral code as before")]
fn same_code(world: &mut Weft) {
    let [.., (_, before), (_, now)] = world.history.as_slice() else {
        panic!("asked once only");
    };
    assert_eq!(code_from(&before.stdout), code_from(&now.stdout));
}

async fn attribute(world: &mut Weft, code: Option<&str>, login: &str) {
    let state = world.control_plane.as_ref().expect("the control plane is not running");
    let referred = GitHubLogin::parse(login).unwrap();
    let team = TeamId::own(&referred);
    state.referrals().attribute(code, &referred, &team).await.unwrap();
    world.referred_team = Some(team);
}

#[given(regex = r#"^a new person signs up with referral code "([^"]+)"$"#)]
async fn signs_up_with_raw_code(world: &mut Weft, code: String) {
    attribute(world, Some(&code), "hubot").await;
}

#[given("a new person signs up with my referral code")]
async fn signs_up_with_mine(world: &mut Weft) {
    if world.referral_code.is_none() {
        run_referrals(world).await;
    }
    let code = world.referral_code.clone().expect("no referral code");
    attribute(world, Some(&code), "hubot").await;
}

#[when("I sign up again with that code")]
async fn self_referral(world: &mut Weft) {
    let code = world.referral_code.clone().expect("no referral code");
    attribute(world, Some(&code), "octocat").await;
}

#[then("I still have 0 signed-up referrals")]
async fn still_zero(world: &mut Weft) {
    let outcome = referrals_cli(world).await;
    assert_eq!(outcome.code, 0, "{outcome:?}");
    assert!(outcome.stdout.contains("0 signed up"), "{}", outcome.stdout);
}

fn stripe(world: &Weft) -> &FakeStripe {
    world.stripe.as_ref().expect("the control plane does not bill")
}

/// The billing of the team referred last, with a customer at Stripe and none of its events handled.
async fn at_stripe(world: &Weft) -> (TeamBilling, String) {
    let team = world.referred_team.clone().expect("nobody was referred");
    let customer = stripe(world).make_customer(&team, None).await.unwrap();
    (TeamBilling { customer: Some(customer.clone()), ..TeamBilling::new(team) }, customer)
}

async fn keep(world: &Weft, billing: &TeamBilling) {
    let state = world.control_plane.as_ref().expect("the control plane is not running");
    weft_testkit::billing_store::save(&*state.billing, billing).await;
}

/// The person referred last pays an invoice at Stripe, once: whose it is. No event is sent.
async fn pays(world: &Weft, cents: u64) -> String {
    let (billing, customer) = at_stripe(world).await;
    keep(world, &billing).await;
    if stripe(world).paid_invoices(&customer).await.unwrap().is_empty() {
        let now = world.clock.as_ref().expect("the control plane is not running").now();
        stripe(world).paid_invoice(&customer, None, cents, now);
    }
    customer
}

async fn paid_invoice(world: &mut Weft, cents: u64) {
    let customer = pays(world, cents).await;
    let event = serde_json::json!({
        "id": "evt_referral",
        "type": "invoice.paid",
        "data": {"object": {
            "id": "in_referral",
            "object": "invoice",
            "customer": customer,
            "amount_paid": cents,
            "status": "paid"
        }}
    });
    let answer = super::billing::deliver(world, event.to_string(), SECRET).await;
    assert_eq!(answer, 200, "invoice.paid webhook");
}

#[when(regex = r"^their first paid invoice clears for \$(\d+)(?: again)?$")]
async fn first_paid(world: &mut Weft, dollars: u64) {
    paid_invoice(world, dollars * 100).await;
}

#[when("their first invoice clears for $0")]
async fn zero_invoice(world: &mut Weft) {
    paid_invoice(world, 0).await;
}

#[given(regex = r"^they pay \$(\d+), and Stripe's event of it does not arrive$")]
#[when(regex = r"^they pay \$(\d+), and Stripe's event of it does not arrive$")]
async fn pay_unheard(world: &mut Weft, dollars: u64) {
    pays(world, dollars * 100).await;
}

#[given("they paid for the plan two months ago and ended it since, and no event of Stripe's arrived")]
async fn paid_long_ago(world: &mut Weft) {
    let (mut billing, customer) = at_stripe(world).await;
    let team = billing.team.clone();
    let asked = NewCheckout {
        team: team.clone(),
        price: PLAN_PRICE.to_owned(),
        quantity: 1,
        customer: Some(customer),
        promo_code: None,
        success_url: "https://weft.test/team".to_owned(),
        cancel_url: "https://weft.test/team".to_owned(),
    };
    let session = stripe(world).start_checkout(&asked).await.unwrap().id;
    stripe(world).pay(&session);
    let plan = stripe(world).subscriptions_for(&team).remove(0).id;
    stripe(world).set_status(&plan, "canceled");
    (billing.subscription, billing.standing) = (Some(plan), PlanStanding::Lapsed);
    keep(world, &billing).await;
    let two_months = Duration::from_secs(60 * 24 * 60 * 60);
    world.clock.as_ref().expect("the control plane is not running").advance(two_months);
}

#[given("Stripe refuses to show their invoices")]
async fn refuses_their_invoices(world: &mut Weft) {
    let (_, customer) = at_stripe(world).await;
    stripe(world).delete_customer(&customer);
}

#[given(regex = r"^(\d+) people sign up with my referral code$")]
async fn many_sign_up(world: &mut Weft, people: usize) {
    run_referrals(world).await;
    let code = world.referral_code.clone().expect("no referral code");
    for n in 0..people {
        attribute(world, Some(&code), &format!("friend{n}")).await;
    }
}

#[given("another person signs up with my referral code")]
async fn another_signs_up(world: &mut Weft) {
    world.clock.as_ref().expect("the control plane is not running").advance(Duration::from_secs(60));
    let code = world.referral_code.clone().expect("no referral code");
    attribute(world, Some(&code), "monalisa").await;
}

/// One pass. It is given nothing but the stores, so it is that of a control plane that has just started as well.
#[when("the control plane asks Stripe who of the referred has paid")]
#[when("the control plane starts again and asks Stripe who of the referred has paid")]
async fn asks_by_itself(world: &mut Weft) {
    let state = world.control_plane.as_ref().expect("the control plane is not running");
    weft_control_plane::referral_pass::pass(state).await;
}

#[then(regex = r"^Stripe holds one credit of \$(\d+)$")]
fn one_credit(world: &mut Weft, dollars: u64) {
    let cents: Vec<_> = stripe(world).credited().iter().map(|credited| credited.cents).collect();
    assert_eq!(cents, [dollars * 100]);
}

#[then("Stripe holds no credit")]
fn no_credit(world: &mut Weft) {
    assert_eq!(stripe(world).credited(), []);
}
