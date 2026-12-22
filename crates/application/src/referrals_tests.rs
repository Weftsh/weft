use std::future::Future;
use std::pin::pin;
use std::task::{Context, Waker};
use weft_adapter_fakes::{
    Credited, FakeStripe, ManualClock, MemoryBilling, MemoryReferrals, PLAN_PRICE, SequentialIds, TestTokens,
};

use weft_domain::{GitHubLogin, PlanStanding, Referral, ReferralStanding, TeamBilling, TeamId, reward_cents};
use weft_ports::{BillingProvider, BillingStore, Clock, NewCheckout, ReferralStore};
use weft_testkit::billing_store::save;

use super::{PaidInvoice, ReferralRewards, Referrals};

fn login(s: &str) -> GitHubLogin {
    GitHubLogin::parse(s).unwrap()
}

/// A paid invoice for no subscription, as one made by hand at Stripe is.
fn by(customer: &str, amount_paid: i64) -> PaidInvoice {
    PaidInvoice { customer: Some(customer.to_owned()), amount_paid, ..PaidInvoice::default() }
}

/// `team` pays for a plan at Stripe: its subscription.
fn paid_by(stripe: &FakeStripe, team: &TeamId) -> String {
    let asked = NewCheckout {
        team: team.clone(),
        price: PLAN_PRICE.to_owned(),
        quantity: 1,
        customer: None,
        promo_code: None,
        success_url: "https://weft.test/team".to_owned(),
        cancel_url: "https://weft.test/team".to_owned(),
    };
    stripe.pay(&weft_testkit::block_on(stripe.start_checkout(&asked)).unwrap().id);
    stripe.subscriptions_for(team).remove(0).id
}

fn world() -> (MemoryReferrals, MemoryBilling, FakeStripe, TestTokens, SequentialIds, ManualClock) {
    (
        MemoryReferrals::default(),
        MemoryBilling::default(),
        FakeStripe::default(),
        TestTokens::default(),
        SequentialIds::default(),
        ManualClock::at(1_000),
    )
}

#[test]
fn mints_a_stable_code_and_shows_stats() {
    let (store, billing, stripe, tokens, ids, clock) = world();
    let referrals = Referrals { store: &store, tokens: &tokens, ids: &ids, clock: &clock };
    let shown = weft_testkit::block_on(referrals.show(&login("octocat"))).unwrap();
    assert_eq!(shown.code.len(), 10);
    assert_eq!(shown.link, format!("https://weft.sh/r/{}", shown.code));
    assert_eq!(shown.stats.signed_up, 0);
    let again = weft_testkit::block_on(referrals.show(&login("octocat"))).unwrap();
    assert_eq!(again.code, shown.code);
    let _ = (billing, stripe);
}

#[test]
fn attributes_once_and_refuses_self_and_invalid_codes() {
    let (store, _billing, _stripe, tokens, ids, clock) = world();
    let referrals = Referrals { store: &store, tokens: &tokens, ids: &ids, clock: &clock };
    let referrer = login("octocat");
    let referred = login("hubot");
    let code = weft_testkit::block_on(referrals.ensure_code(&referrer)).unwrap();
    let team = TeamId::own(&referred);
    let kept =
        weft_testkit::block_on(referrals.attribute(Some(&code.code), &referred, &team)).unwrap().unwrap();
    assert_eq!(kept.referrer, referrer);
    assert_eq!(kept.standing, ReferralStanding::Pending);
    let again =
        weft_testkit::block_on(referrals.attribute(Some(&code.code), &referred, &team)).unwrap().unwrap();
    assert_eq!(again.id, kept.id);
    assert!(
        weft_testkit::block_on(referrals.attribute(Some(&code.code), &referrer, &TeamId::own(&referrer)))
            .unwrap()
            .is_none()
    );
    assert!(
        weft_testkit::block_on(referrals.attribute(Some("https://x.com"), &referred, &team))
            .unwrap()
            .is_none()
    );
    assert!(
        weft_testkit::block_on(referrals.attribute(Some("notacode"), &referred, &team)).unwrap().is_none()
    );
    assert!(weft_testkit::block_on(referrals.attribute(None, &referred, &team)).unwrap().is_none());
}

#[test]
fn credits_on_first_paid_invoice_once_and_ignores_zero() {
    let (store, billing, stripe, tokens, ids, clock) = world();
    let referrals = Referrals { store: &store, tokens: &tokens, ids: &ids, clock: &clock };
    let referrer = login("octocat");
    let referred = login("hubot");
    let code = weft_testkit::block_on(referrals.ensure_code(&referrer)).unwrap();
    let team = TeamId::own(&referred);
    weft_testkit::block_on(referrals.attribute(Some(&code.code), &referred, &team)).unwrap().unwrap();
    let mut referred_billing = TeamBilling::new(team);
    referred_billing.customer = Some("cus_referred".into());
    weft_testkit::block_on(save(&billing, &referred_billing));

    let rewards = ReferralRewards { referrals: &store, billing: &billing, stripe: &stripe, clock: &clock };
    assert!(weft_testkit::block_on(rewards.on_paid_invoice(&by("cus_referred", 0))).unwrap().is_none());
    let awarded = weft_testkit::block_on(rewards.on_paid_invoice(&by("cus_referred", 500))).unwrap().unwrap();
    assert_eq!(awarded.amount_cents, reward_cents());
    assert_eq!(awarded.referrer_team, TeamId::own(&referrer));
    assert_eq!(stripe.balance_credits().into_values().collect::<Vec<_>>(), [awarded.stripe_balance_tx]);
    assert!(weft_testkit::block_on(rewards.on_paid_invoice(&by("cus_referred", 500))).unwrap().is_none());
    assert_eq!(stripe.balance_credits().len(), 1);
}

/// A first payment's invoice is often handled before the event that stores the team's customer: Stripe knows from the
/// first moment whose subscription it is for.
#[test]
fn credits_for_an_invoice_that_comes_before_the_teams_customer_is_stored() {
    let (store, billing, stripe, tokens, ids, clock) = world();
    let referrals = Referrals { store: &store, tokens: &tokens, ids: &ids, clock: &clock };
    let code = weft_testkit::block_on(referrals.ensure_code(&login("octocat"))).unwrap();
    let referred = TeamId::own(&login("hubot"));
    weft_testkit::block_on(referrals.attribute(Some(&code.code), &login("hubot"), &referred)).unwrap();
    let rewards = ReferralRewards { referrals: &store, billing: &billing, stripe: &stripe, clock: &clock };
    let mut invoice = by("cus_nobody_stored", 500);
    assert!(weft_testkit::block_on(rewards.on_paid_invoice(&invoice)).unwrap().is_none());

    invoice.subscription = Some("sub_of_something_else".to_owned());
    assert!(weft_testkit::block_on(rewards.on_paid_invoice(&invoice)).unwrap().is_none(), "not Weft's");

    invoice.subscription = Some(paid_by(&stripe, &referred));
    let awarded = weft_testkit::block_on(rewards.on_paid_invoice(&invoice)).unwrap().unwrap();
    assert_eq!((awarded.referred_team, awarded.amount_cents), (referred, reward_cents()));
}

/// Hubot signs up with octocat's code: the referral, pending.
fn hubot_signs_up(
    store: &MemoryReferrals,
    (tokens, ids, clock): (&TestTokens, &SequentialIds, &ManualClock),
) -> Referral {
    let referrals = Referrals { store, tokens, ids, clock };
    let code = weft_testkit::block_on(referrals.ensure_code(&login("octocat"))).unwrap().code;
    let hubot = login("hubot");
    weft_testkit::block_on(referrals.attribute(Some(&code), &hubot, &TeamId::own(&hubot))).unwrap().unwrap()
}

/// A month bought for $1 with a promotion code credits $1: $5 would let a person pay for their plan with accounts of
/// their own.
#[test]
fn credits_no_more_than_the_invoice_collected() {
    let (store, billing, stripe, tokens, ids, clock) = world();
    let referral = hubot_signs_up(&store, (&tokens, &ids, &clock));
    let invoice = PaidInvoice {
        subscription: Some(paid_by(&stripe, &referral.referred_team)),
        amount_paid: 100,
        ..PaidInvoice::default()
    };
    let rewards = ReferralRewards { referrals: &store, billing: &billing, stripe: &stripe, clock: &clock };
    let awarded = weft_testkit::block_on(rewards.on_paid_invoice(&invoice)).unwrap().unwrap();
    assert_eq!(awarded.amount_cents, 100);
    assert_eq!(stripe.credited().iter().map(|credited| credited.cents).collect::<Vec<_>>(), [100]);
    let referrals = Referrals { store: &store, tokens: &tokens, ids: &ids, clock: &clock };
    let shown = weft_testkit::block_on(referrals.show(&referral.referrer)).unwrap().stats;
    assert_eq!((shown.converted, shown.earned_cents, shown.free_months), (1, 100, 0));
}

/// A control plane credited $1 at Stripe and stopped before it marked the referral. The next invoice is for $5, and
/// Stripe takes a key again only with what it was first sent. The key is the referral's own id, as every release before
/// sent it: under another, a credit one of them made and did not mark would be made twice.
#[test]
fn finishes_a_credit_that_was_not_marked_with_the_amount_it_began_with() {
    let (store, billing, stripe, tokens, ids, clock) = world();
    let referral = hubot_signs_up(&store, (&tokens, &ids, &clock));
    let referrer = TeamId::own(&referral.referrer);
    let customer = weft_testkit::block_on(stripe.make_customer(&referrer, None)).unwrap();
    weft_testkit::block_on(store.settle_award(&referral.id, &customer, 100, clock.now())).unwrap().unwrap();
    let begun = weft_testkit::block_on(stripe.credit_balance(&customer, 100, &referral.id, "Weft")).unwrap();

    let subscription = Some(paid_by(&stripe, &referral.referred_team));
    let invoice = PaidInvoice { subscription, amount_paid: 500, ..PaidInvoice::default() };
    let rewards = ReferralRewards { referrals: &store, billing: &billing, stripe: &stripe, clock: &clock };
    let awarded = weft_testkit::block_on(rewards.on_paid_invoice(&invoice)).unwrap().unwrap();
    assert_eq!((awarded.amount_cents, awarded.stripe_balance_tx), (100, begun));
    assert_eq!(stripe.credited().len(), 1);
}

/// The operator deleted the referrer's customer in Stripe's dashboard: every try was refused, and so was every later
/// invoice's.
#[test]
fn a_referrer_whose_customer_was_deleted_is_credited_as_another_once() {
    let (store, billing, stripe, tokens, ids, clock) = world();
    let referral = hubot_signs_up(&store, (&tokens, &ids, &clock));
    let referrer = TeamId::own(&referral.referrer);
    let deleted = weft_testkit::block_on(stripe.make_customer(&referrer, None)).unwrap();
    let kept = TeamBilling { customer: Some(deleted.clone()), ..TeamBilling::new(referrer.clone()) };
    weft_testkit::block_on(save(&billing, &kept));
    stripe.delete_customer(&deleted);

    let subscription = Some(paid_by(&stripe, &referral.referred_team));
    let invoice = PaidInvoice { subscription, amount_paid: 500, ..PaidInvoice::default() };
    let rewards = ReferralRewards { referrals: &store, billing: &billing, stripe: &stripe, clock: &clock };
    weft_testkit::block_on(rewards.on_paid_invoice(&invoice)).unwrap().unwrap();
    assert!(weft_testkit::block_on(rewards.on_paid_invoice(&invoice)).unwrap().is_none(), "sent again");
    let customer = weft_testkit::block_on(billing.billing(&referrer)).unwrap().unwrap().customer.unwrap();
    assert_ne!(customer, deleted, "the one its next invoice goes to");
    assert_eq!(stripe.credited(), [Credited { customer, cents: 500 }]);
}

/// As above, and the control plane stopped before it marked the credit it made for the other customer: the next try is
/// still that credit's, under a key that names whom it is for.
#[test]
fn finishes_a_credit_made_for_a_customer_in_place_of_one_that_is_gone() {
    let (store, billing, stripe, tokens, ids, clock) = world();
    let referral = hubot_signs_up(&store, (&tokens, &ids, &clock));
    let referrer = TeamId::own(&referral.referrer);
    let deleted = weft_testkit::block_on(stripe.make_customer(&referrer, None)).unwrap();
    weft_testkit::block_on(store.settle_award(&referral.id, &deleted, 500, clock.now())).unwrap().unwrap();
    stripe.delete_customer(&deleted);
    let next = weft_testkit::block_on(stripe.make_customer(&referrer, Some(&deleted))).unwrap();
    let kept = TeamBilling { customer: Some(next.clone()), ..TeamBilling::new(referrer) };
    weft_testkit::block_on(save(&billing, &kept));
    let key = format!("{}-{next}", referral.id);
    let begun = weft_testkit::block_on(stripe.credit_balance(&next, 500, &key, "Weft")).unwrap();

    let subscription = Some(paid_by(&stripe, &referral.referred_team));
    let invoice = PaidInvoice { subscription, amount_paid: 500, ..PaidInvoice::default() };
    let rewards = ReferralRewards { referrals: &store, billing: &billing, stripe: &stripe, clock: &clock };
    let awarded = weft_testkit::block_on(rewards.on_paid_invoice(&invoice)).unwrap().unwrap();
    assert_eq!(awarded.stripe_balance_tx, begun);
    assert_eq!(stripe.credited(), [Credited { customer: next, cents: 500 }]);
}

#[test]
fn creates_a_stripe_customer_for_a_referrer_without_one() {
    let (store, billing, stripe, tokens, ids, clock) = world();
    let referrals = Referrals { store: &store, tokens: &tokens, ids: &ids, clock: &clock };
    let code = weft_testkit::block_on(referrals.ensure_code(&login("octocat"))).unwrap();
    let referred = login("hubot");
    let team = TeamId::own(&referred);
    weft_testkit::block_on(referrals.attribute(Some(&code.code), &referred, &team)).unwrap();
    let mut referred_billing = TeamBilling::new(team);
    referred_billing.customer = Some("cus_paid".into());
    weft_testkit::block_on(save(&billing, &referred_billing));
    let rewards = ReferralRewards { referrals: &store, billing: &billing, stripe: &stripe, clock: &clock };
    let awarded = weft_testkit::block_on(rewards.on_paid_invoice(&by("cus_paid", 500))).unwrap().unwrap();
    let referrer_billing =
        weft_testkit::block_on(billing.billing(&TeamId::own(&login("octocat")))).unwrap().unwrap();
    assert!(referrer_billing.customer.is_some(), "{referrer_billing:?}");
    assert!(!awarded.stripe_balance_tx.is_empty());
}

/// Two webhooks at once: a paid invoice of someone the person referred, and the plan they pay for themselves. Stripe
/// makes the credit's customer in between.
#[test]
fn a_plan_paid_for_while_the_credit_is_made_is_kept() {
    let (store, billing, stripe, tokens, ids, clock) = world();
    let referrals = Referrals { store: &store, tokens: &tokens, ids: &ids, clock: &clock };
    let code = weft_testkit::block_on(referrals.ensure_code(&login("octocat"))).unwrap();
    let referred = TeamId::own(&login("hubot"));
    weft_testkit::block_on(referrals.attribute(Some(&code.code), &login("hubot"), &referred)).unwrap();
    let paid = TeamBilling { customer: Some("cus_referred".into()), ..TeamBilling::new(referred) };
    weft_testkit::block_on(save(&billing, &paid));
    stripe.takes_its_time();

    let rewards = ReferralRewards { referrals: &store, billing: &billing, stripe: &stripe, clock: &clock };
    let invoice = by("cus_referred", 500);
    let mut credit = pin!(rewards.on_paid_invoice(&invoice));
    let cx = &mut Context::from_waker(Waker::noop());
    assert!(credit.as_mut().poll(cx).is_pending(), "Stripe is making the customer");
    let referrer = TeamId::own(&login("octocat"));
    let plan = TeamBilling {
        customer: Some("cus_octocat".into()),
        subscription: Some("sub_octocat".into()),
        standing: PlanStanding::Active,
        ..TeamBilling::new(referrer.clone())
    };
    let mut kept = pin!(save(&billing, &plan));
    let waits = kept.as_mut().poll(cx).is_pending();
    weft_testkit::block_on(credit).unwrap().unwrap();
    if waits {
        weft_testkit::block_on(kept);
    }
    assert_eq!(weft_testkit::block_on(billing.billing(&referrer)).unwrap().as_ref(), Some(&plan));
}
