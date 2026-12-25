//! One credit for one referral, also after Stripe forgot the key: the rules of `specs/tla/ReferralReward.tla`, each
//! held to the version of the model that breaks without it.

use std::pin::pin;
use std::task::{Context, Waker};

use weft_adapter_fakes::{Credited, FakeStripe, ManualClock, MemoryBilling, MemoryReferrals};
use weft_domain::{GitHubLogin, Referral, ReferralStanding, TeamBilling, TeamId, reward_cents};
use weft_ports::{BillingError, BillingProvider, BillingStore, Clock, ReferralStore};
use weft_testkit::billing_store::save;
use weft_testkit::block_on;

use super::{Awarded, PaidInvoice, ReferralError, ReferralRewards};

const DESCRIPTION: &str = "Weft referral: hubot signed up";

/// Hubot signed up with octocat's code and pays; octocat's customer is the first of `customers`.
struct World {
    referrals: MemoryReferrals,
    billing: MemoryBilling,
    stripe: FakeStripe,
    clock: ManualClock,
    customers: [String; 3],
}

impl World {
    fn new() -> Self {
        let (referrals, billing) = (MemoryReferrals::default(), MemoryBilling::default());
        let (stripe, clock) = (FakeStripe::default(), ManualClock::at(1_000));
        let hubot = GitHubLogin::parse("hubot").unwrap();
        let referral = Referral {
            id: "rfr_1".to_owned(),
            referrer: GitHubLogin::parse("octocat").unwrap(),
            referred_team: TeamId::own(&hubot),
            referred_login: hubot.clone(),
            code: "octocat123".to_owned(),
            standing: ReferralStanding::Pending,
            amount_cents: reward_cents(),
            award_customer: None,
            award_moved_to: None,
            stripe_balance_tx: None,
            created_at: clock.now(),
            credited_at: None,
        };
        block_on(referrals.attribute(referral)).unwrap();
        let paid =
            TeamBilling { customer: Some("cus_hubot".into()), ..TeamBilling::new(TeamId::own(&hubot)) };
        block_on(save(&billing, &paid));
        let customers = ["a", "b", "c"]
            .map(|team| block_on(stripe.make_customer(&TeamId::parse(team).unwrap(), None)).unwrap());
        let world = Self { referrals, billing, stripe, clock, customers };
        world.octocat_is(&world.customers[0]);
        world
    }

    fn octocat() -> TeamId {
        TeamId::own(&GitHubLogin::parse("octocat").unwrap())
    }

    /// The referrer has `customer` from now on, as after they paid at a checkout opened earlier.
    fn octocat_is(&self, customer: &str) {
        let kept = TeamBilling { customer: Some(customer.to_owned()), ..TeamBilling::new(Self::octocat()) };
        block_on(save(&self.billing, &kept));
    }

    fn octocats_customer(&self) -> String {
        block_on(self.billing.billing(&Self::octocat())).unwrap().unwrap().customer.unwrap()
    }

    async fn reward(&self) -> Result<Option<Awarded>, ReferralError> {
        let Self { referrals, billing, stripe, clock, .. } = self;
        let invoice =
            PaidInvoice { customer: Some("cus_hubot".into()), amount_paid: 500, subscription: None };
        ReferralRewards { referrals, billing, stripe, clock }.on_paid_invoice(&invoice).await
    }

    /// A try whose control plane stops as soon as `until` is so.
    fn stops_once(&self, until: impl Fn(&Self) -> bool) {
        self.stripe.takes_its_time();
        let mut stopped = pin!(self.reward());
        while !until(self) {
            assert!(stopped.as_mut().poll(&mut Context::from_waker(Waker::noop())).is_pending());
        }
    }

    fn referral(&self) -> Referral {
        let hubot = TeamId::own(&GitHubLogin::parse("hubot").unwrap());
        block_on(self.referrals.referral_for_team(&hubot)).unwrap().unwrap()
    }

    /// There is one credit, on `customer`, and the referral is marked with it.
    fn is_credited_once_to(&self, customer: &str) {
        assert_eq!(self.stripe.credited(), [Credited { customer: customer.to_owned(), cents: 500 }]);
        self.is_marked_with(&block_on(self.stripe.credits(customer)).unwrap()[0].id);
    }

    fn is_marked_with(&self, tx: &str) {
        let referral = self.referral();
        assert_eq!(referral.standing, ReferralStanding::Credited);
        assert_eq!(referral.stripe_balance_tx.as_deref(), Some(tx));
    }
}

/// `must-fail-key`: only the key stopped a second credit, and Stripe may forget it after a day.
#[test]
fn a_credit_that_was_not_marked_is_found_after_stripe_forgot_its_key() {
    let world = World::new();
    world.stops_once(|world| !world.stripe.credited().is_empty());
    assert_eq!(world.referral().standing, ReferralStanding::Pending);
    let first = block_on(world.stripe.credits(&world.customers[0])).unwrap().remove(0);
    assert_eq!(first.description.as_deref(), Some(DESCRIPTION), "what every release has sent");
    assert_eq!(
        world.stripe.balance_credits().into_iter().collect::<Vec<_>>(),
        [("rfr_1".into(), first.id.clone())]
    );
    world.stripe.forget_keys();
    let awarded = block_on(world.reward()).unwrap().unwrap();
    assert_eq!(awarded.stripe_balance_tx, first.id);
    world.is_credited_once_to(&world.customers[0]);
}

/// `must-fail-now`: credited to whoever the referrer is by now, a credit on its way to the first is a second one.
#[test]
fn the_credit_goes_to_the_customer_written_first() {
    let world = World::new();
    world.stripe.credits_fail(Some(BillingError::Unreachable("no route".to_owned())));
    block_on(world.reward()).unwrap_err();
    world.octocat_is(&world.customers[1]);
    world.stripe.credits_fail(None);
    block_on(world.reward()).unwrap().unwrap();
    world.is_credited_once_to(&world.customers[0]);
}

/// `must-fail-unwritten`: the customer in a deleted one's place is written as well, or the next try credits a third.
#[test]
fn a_credit_moved_from_a_deleted_customer_is_found_where_it_went() {
    let world = World::new();
    let [a, b, c] = &world.customers;
    world.stripe.credits_fail(Some(BillingError::Unreachable("no route".to_owned())));
    block_on(world.reward()).unwrap_err();
    world.stripe.credits_fail(None);
    world.stripe.delete_customer(a);
    world.octocat_is(b);
    world.stops_once(|world| !world.stripe.credited().is_empty());
    assert_eq!(world.stripe.balance_credits().into_keys().collect::<Vec<_>>(), [format!("rfr_1-{b}")]);
    world.octocat_is(c);
    world.stripe.forget_keys();
    block_on(world.reward()).unwrap().unwrap();
    world.is_credited_once_to(b);
}

/// The release before credited the referrer's current customer whatever was written. Its credit is told by the
/// description alone, exactly.
#[test]
fn a_credit_an_earlier_release_made_for_the_current_customer_is_marked() {
    let world = World::new();
    let [a, b, _] = &world.customers;
    block_on(world.referrals.settle_award("rfr_1", a, 500, world.clock.now())).unwrap();
    world.octocat_is(b);
    let credit = |cents, key, said| block_on(world.stripe.credit_balance(b, cents, key, said)).unwrap();
    let made = credit(300, "rfr_1-b", DESCRIPTION);
    credit(500, "rfr_2", "Weft referral: hubot2 signed up");
    let awarded = block_on(world.reward()).unwrap().unwrap();
    assert_eq!(awarded.stripe_balance_tx, made);
    world.is_marked_with(&made);
    assert_eq!(world.stripe.credited().len(), 2, "nothing was sent");
}

#[test]
fn a_look_that_fails_credits_nothing_and_the_event_is_tried_again() {
    for error in [BillingError::Unreachable("no route".into()), BillingError::Refused("may not read".into())]
    {
        let world = World::new();
        world.stripe.credits_fail(Some(error.clone()));
        assert_eq!(block_on(world.reward()), Err(ReferralError::Billing(error)));
        assert_eq!(world.stripe.credited(), []);
        assert_eq!(world.referral().standing, ReferralStanding::Pending);
        world.stripe.credits_fail(None);
        block_on(world.reward()).unwrap().unwrap();
        world.is_credited_once_to(&world.customers[0]);
    }
}

/// The written customer's look works and finds nothing. The release before credited the current one, whose look fails: a
/// failure that is passed over sends a second credit, to the written one.
#[test]
fn a_look_at_the_current_customer_that_fails_sends_nothing_to_the_written_one() {
    for error in [BillingError::Unreachable("no route".into()), BillingError::Refused("may not read".into())]
    {
        let world = World::new();
        let [a, b, _] = &world.customers;
        block_on(world.referrals.settle_award("rfr_1", a, 500, world.clock.now())).unwrap();
        world.octocat_is(b);
        let made = block_on(world.stripe.credit_balance(b, 500, "rfr_1-b", DESCRIPTION)).unwrap();
        world.stripe.credits_fail_of(b, Some(error.clone()));
        assert_eq!(block_on(world.stripe.credits(a)), Ok(vec![]), "the first look works");
        assert_eq!(block_on(world.reward()), Err(ReferralError::Billing(error)));
        assert_eq!(
            world.stripe.credited(),
            [Credited { customer: b.clone(), cents: 500 }],
            "nothing was sent"
        );
        assert_eq!(world.referral().standing, ReferralStanding::Pending);
        world.stripe.credits_fail_of(b, None);
        assert_eq!(block_on(world.reward()).unwrap().unwrap().stripe_balance_tx, made);
        world.is_credited_once_to(b);
    }
}

#[test]
fn a_deleted_current_customer_does_not_stop_the_credit_to_the_written_one() {
    let world = World::new();
    let [a, b, _] = &world.customers;
    block_on(world.referrals.settle_award("rfr_1", a, 500, world.clock.now())).unwrap();
    world.octocat_is(b);
    world.stripe.delete_customer(b);
    block_on(world.reward()).unwrap().unwrap();
    world.is_credited_once_to(a);
    assert_eq!(world.referral().award_moved_to, None);
    assert_eq!(world.octocats_customer(), *b, "none was made in its place");
}

/// Deleted after the look, so that the credit is what says so; and the one in its place is gone as well.
#[test]
fn a_customer_deleted_before_the_credit_is_replaced_and_one_gone_as_well_ends_the_try() {
    let world = World::new();
    let [a, b, _] = &world.customers;
    world.stripe.takes_its_time();
    let mut reward = pin!(world.reward());
    assert!(reward.as_mut().poll(&mut Context::from_waker(Waker::noop())).is_pending(), "it looks");
    world.stripe.delete_customer(a);
    world.octocat_is(b);
    world.stripe.delete_customer(b);
    let ended = block_on(reward);
    assert!(matches!(ended, Err(ReferralError::Billing(BillingError::NoCustomer(_)))), "{ended:?}");
    assert_eq!((world.stripe.credited(), world.referral().award_moved_to.as_ref()), (vec![], Some(b)));
    block_on(world.reward()).unwrap().unwrap();
    let next = world.octocats_customer();
    assert!(!world.customers.contains(&next), "another was made");
    world.is_credited_once_to(&next);
}

/// Two control planes with an event each, one step of either after the other in every order there is, and at each step
/// that waits for Stripe the referrer's billing lock is free.
#[test]
fn two_rewards_at_once_make_one_credit_and_one_of_them_says_so() {
    for order in 0..1_u32 << 6 {
        let world = World::new();
        world.stripe.takes_its_time();
        let mut tries = [Box::pin(world.reward()), Box::pin(world.reward())];
        let mut said = [None, None];
        for step in 0..12 {
            // The first six steps as `order` has them; then each in turn, until both are done.
            let one = if step < 6 { order >> step & 1 } else { step & 1 } as usize;
            if said[one].is_none()
                && let std::task::Poll::Ready(done) =
                    tries[one].as_mut().poll(&mut Context::from_waker(Waker::noop()))
            {
                said[one] = Some(done.unwrap());
            }
            let octocat = World::octocat();
            let free =
                pin!(world.billing.lock_billing(&octocat)).poll(&mut Context::from_waker(Waker::noop()));
            assert!(free.is_ready(), "the lock is held at step {step} of {order:06b}");
        }
        let awarded = said.into_iter().map(|said| said.expect("done")).filter(Option::is_some).count();
        assert_eq!(awarded, 1, "{order:06b}");
        world.is_credited_once_to(&world.customers[0]);
    }
}
