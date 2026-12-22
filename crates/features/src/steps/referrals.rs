//! `referrals.feature`: personal referral codes, signup attribution, and Stripe credits on the first paid
//! invoice (decision 0198), against the real control plane and CLI with Stripe in memory.

use std::sync::Arc;

use cucumber::{given, then, when};
use weft_adapter_crypto::HmacSha256;
use weft_adapter_fakes::FakeStripe;
use weft_domain::{GitHubLogin, TeamBilling, TeamId};
use weft_ports::{Clock, MessageAuth};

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

async fn paid_invoice(world: &mut Weft, amount_paid: i64) {
    let state = world.control_plane.as_ref().expect("the control plane is not running");
    let team = world.referred_team.clone().expect("nobody was referred");
    let customer = format!("cus_referred_{}", team.as_str());
    let mut billing = TeamBilling::new(team);
    billing.customer = Some(customer.clone());
    weft_testkit::billing_store::save(&*state.billing, &billing).await;

    let event = serde_json::json!({
        "id": "evt_referral",
        "type": "invoice.paid",
        "data": {"object": {
            "id": "in_referral",
            "object": "invoice",
            "customer": customer,
            "amount_paid": amount_paid,
            "status": "paid"
        }}
    });
    let body = event.to_string();
    let now = world.clock.as_ref().expect("clock").now().as_millis() / 1000;
    let tag: String = HmacSha256::new(SECRET)
        .sign(format!("{now}.{body}").as_bytes())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    let url = format!("{}/v1/webhooks/stripe", world.api.clone().expect("api"));
    let answer = tokio::task::spawn_blocking(move || {
        let agent: ureq::Agent = ureq::Agent::config_builder().http_status_as_error(false).build().into();
        agent
            .post(&url)
            .header("stripe-signature", &format!("t={now},v1={tag}"))
            .send(&body)
            .unwrap()
            .status()
            .as_u16()
    })
    .await
    .unwrap();
    assert_eq!(answer, 200, "invoice.paid webhook");
    world.stripe_answer = Some(answer);
}

#[when(regex = r"^their first paid invoice clears for \$(\d+)(?: again)?$")]
async fn first_paid(world: &mut Weft, dollars: u64) {
    paid_invoice(world, (dollars * 100) as i64).await;
}

#[when("their first invoice clears for $0")]
async fn zero_invoice(world: &mut Weft) {
    paid_invoice(world, 0).await;
}
