use std::collections::BTreeMap;
use std::pin::pin;
use std::task::{Context, Poll, Waker};

use weft_adapter_fakes::{Credited, FakeStripe, ManualClock, MemoryBilling, MemoryReferrals, PLAN_PRICE};
use weft_domain::{GitHubLogin, ReferralStanding, TeamBilling, reward_cents};
use weft_ports::{BillingError, NewCheckout};
use weft_testkit::billing_store::save;
use weft_testkit::block_on;

use super::*;

const MONTH: Duration = Duration::from_secs(30 * 24 * 60 * 60);

fn team(login: &str) -> TeamId {
    TeamId::own(&GitHubLogin::parse(login).unwrap())
}

/// Octocat referred others, and both octocat and hubot have a customer at Stripe.
struct World {
    referrals: MemoryReferrals,
    billing: MemoryBilling,
    stripe: FakeStripe,
    clock: ManualClock,
    octocats: String,
    hubots: String,
}

impl World {
    fn new() -> Self {
        let (billing, stripe) = (MemoryBilling::default(), FakeStripe::default());
        let [octocats, hubots] = ["octocat", "hubot"].map(|login| {
            let customer = block_on(stripe.make_customer(&team(login), None)).unwrap();
            let kept = TeamBilling { customer: Some(customer.clone()), ..TeamBilling::new(team(login)) };
            block_on(save(&billing, &kept));
            customer
        });
        let (referrals, clock) = (MemoryReferrals::default(), ManualClock::at(1_000));
        Self { referrals, billing, stripe, clock, octocats, hubots }
    }

    fn rewards(&self) -> ReferralRewards<'_, MemoryReferrals, MemoryBilling, FakeStripe, ManualClock> {
        let Self { referrals, billing, stripe, clock, .. } = self;
        ReferralRewards { referrals, billing, stripe, clock }
    }

    /// `login` signed up with octocat's code.
    fn refers(&self, login: &str) -> Referral {
        let referral = Referral {
            id: format!("rfr_{login}"),
            referrer: GitHubLogin::parse("octocat").unwrap(),
            referred_team: team(login),
            referred_login: GitHubLogin::parse(login).unwrap(),
            code: "octocat123".to_owned(),
            standing: ReferralStanding::Pending,
            amount_cents: reward_cents(),
            award_customer: None,
            award_moved_to: None,
            stripe_balance_tx: None,
            created_at: self.clock.now(),
            credited_at: None,
        };
        block_on(self.referrals.attribute(referral)).unwrap()
    }

    /// Hubot's customer pays for a plan of `whose` team: its subscription. The first month is $0 with `FIRSTMONTH`.
    fn pays_for_a_plan(&self, whose: &str, promo_code: Option<&str>) -> String {
        let asked = NewCheckout {
            team: team(whose),
            price: PLAN_PRICE.to_owned(),
            quantity: 1,
            customer: Some(self.hubots.clone()),
            promo_code: promo_code.map(str::to_owned),
            success_url: "https://weft.test/team".to_owned(),
            cancel_url: "https://weft.test/team".to_owned(),
        };
        self.stripe.pay(&block_on(self.stripe.start_checkout(&asked)).unwrap().id);
        self.stripe.subscriptions_for(&team(whose)).remove(0).id
    }

    /// Hubot pays `cents` for `subscription`, or for none, so many months after the epoch.
    fn pays(&self, subscription: Option<&str>, cents: u64, months: u32) {
        let at = Timestamp::default().plus(MONTH * months);
        self.stripe.paid_invoice(&self.hubots, subscription, cents, at);
    }

    /// Asks about hubot, who was referred: what octocat was credited for it.
    fn looks(&self) -> Option<u64> {
        let referral = self.refers("hubot");
        block_on(self.rewards().look(&referral)).unwrap().map(|awarded| awarded.amount_cents)
    }

    fn standing(&self) -> ReferralStanding {
        block_on(self.referrals.referral_for_team(&team("hubot"))).unwrap().unwrap().standing
    }

    fn credited(&self) -> Vec<Credited> {
        self.stripe.credited()
    }

    fn is_credited_once(&self, cents: u64) {
        assert_eq!(self.credited(), [Credited { customer: self.octocats.clone(), cents }]);
        assert_eq!(self.standing(), ReferralStanding::Credited);
    }

    fn still_waits(&self) {
        assert_eq!(self.credited(), []);
        assert_eq!(self.standing(), ReferralStanding::Pending);
    }
}

/// When each of 25 referrals is given in `passes` passes, `apart` from each other, and how many each pass gives.
fn rounds(passes: usize, apart: Duration) -> (Vec<usize>, BTreeMap<String, Vec<Timestamp>>) {
    let world = World::new();
    let referred: Vec<_> = (0..25)
        .map(|n| {
            world.clock.advance(Duration::from_secs(1));
            world.refers(&format!("friend{n}")).id
        })
        .collect();
    let (mut round, mut given, mut order) = (ReferralRound::default(), Vec::new(), Vec::new());
    let mut asked = BTreeMap::<_, Vec<_>>::new();
    for _ in 0..passes {
        // What comes of asking is never told: one that failed is asked about as one that did not.
        let page = block_on(world.rewards().next_waiting(&mut round)).unwrap();
        given.push(page.len());
        for referral in page {
            order.push(referral.id.clone());
            asked.entry(referral.id).or_default().push(world.clock.now());
        }
        world.clock.advance(apart);
    }
    assert!(order.iter().eq(referred.iter().cycle().take(order.len())), "the oldest first: {order:?}");
    let anew = block_on(world.rewards().next_waiting(&mut ReferralRound::default())).unwrap();
    assert_eq!(anew[0].id, referred[0], "a control plane that starts again begins at the oldest");
    (given, asked)
}

#[test]
fn asks_about_ten_at_a_time_and_begins_again_a_day_after_the_last() {
    let (given, asked) = rounds(8, Duration::from_secs(12 * 60 * 60));
    assert_eq!(given, [10, 10, 5, 0, 10, 10, 5, 0]);
    for (id, times) in asked {
        assert_eq!(times.len(), 2, "{id}");
        assert!(times[1].since(times[0]) >= AGAIN_AFTER, "{id} was asked about twice in a day");
    }
}

#[test]
fn reaches_everybody_when_a_round_takes_more_than_a_day() {
    let (given, asked) = rounds(4, Duration::from_secs(20 * 60 * 60));
    assert_eq!((given, asked.len()), (vec![10, 10, 5, 0], 25));
}

#[test]
fn credits_what_was_paid_with_no_event() {
    let world = World::new();
    world.pays_for_a_plan("hubot", None);
    assert_eq!(world.looks(), Some(500));
    world.is_credited_once(500);
}

#[test]
fn credits_an_invoice_for_no_subscription_that_the_teams_customer_paid() {
    let world = World::new();
    world.pays(None, 300, 1);
    assert_eq!(world.looks(), Some(300));
    world.is_credited_once(300);
}

#[test]
fn credits_the_first_paid_invoice_and_none_of_nothing() {
    for (months, first) in [([100, 500], 100), ([0, 500], 500)] {
        let world = World::new();
        let plan = world.pays_for_a_plan("hubot", Some("FIRSTMONTH"));
        world.pays(Some(&plan), months[0], 1);
        world.pays(Some(&plan), months[1], 2);
        assert_eq!(world.looks(), Some(first), "{months:?}");
        world.is_credited_once(first);
    }
}

#[test]
fn passes_over_what_the_customer_paid_for_another_product() {
    let world = World::new();
    let plan = world.pays_for_a_plan("hubot", Some("FIRSTMONTH"));
    let others = world.pays_for_a_plan("other", Some("FIRSTMONTH"));
    world.pays(Some("sub_of_a_shop"), 200, 1);
    world.pays(Some(&others), 300, 2);
    world.pays(Some("sub_of_a_shop"), 200, 3);
    world.pays(Some(&plan), 400, 4);
    assert_eq!(world.looks(), Some(400));
    world.is_credited_once(400);
}

#[test]
fn credits_a_payment_for_a_plan_that_has_ended_since() {
    let world = World::new();
    let plan = world.pays_for_a_plan("hubot", None);
    world.stripe.set_status(&plan, "canceled");
    assert_eq!(world.looks(), Some(500));
    world.is_credited_once(500);
}

#[test]
fn credits_nothing_for_a_team_that_paid_nothing() {
    let world = World::new();
    assert_eq!(world.looks(), None, "no invoice");
    world.still_waits();
    world.pays_for_a_plan("hubot", Some("FIRSTMONTH"));
    assert_eq!(world.looks(), None, "only one of $0");
    world.still_waits();
}

#[test]
fn asks_stripe_nothing_about_a_team_with_no_customer() {
    let world = World::new();
    world.stripe.invoices_fail(Some(BillingError::Unreachable("asked".to_owned())));
    block_on(save(&world.billing, &TeamBilling::new(team("hubot"))));
    assert_eq!(world.looks(), None);
    world.still_waits();
}

#[test]
fn credits_once_whichever_of_the_event_and_the_pass_is_first() {
    for event_first in [true, false] {
        let world = World::new();
        let subscription = Some(world.pays_for_a_plan("hubot", None));
        let referral = world.refers("hubot");
        let event = PaidInvoice { subscription, customer: Some(world.hubots.clone()), amount_paid: 500 };
        let handles = || block_on(world.rewards().on_paid_invoice(&event)).unwrap().is_some();
        let looks = || block_on(world.rewards().look(&referral)).unwrap().is_some();
        let credited = if event_first { [handles(), looks()] } else { [looks(), handles()] };
        assert_eq!(credited, [true, false], "event first: {event_first}");
        world.is_credited_once(500);
    }
}

#[test]
fn a_referral_stripe_does_not_answer_about_waits_and_none_of_its_words_are_told() {
    let words = "No such customer: 'cus_hubot'";
    let failures = [
        (BillingError::Unreachable(words.to_owned()), NotHandled::Unreachable),
        (BillingError::Refused(words.to_owned()), NotHandled::Refused),
    ];
    for (error, told) in failures {
        for fails in [FakeStripe::invoices_fail, FakeStripe::credits_fail] {
            let world = World::new();
            world.pays_for_a_plan("hubot", None);
            let referral = world.refers("hubot");
            fails(&world.stripe, Some(error.clone()));
            let said = block_on(world.rewards().look(&referral)).unwrap_err();
            assert_eq!(said, told);
            assert!(!format!("{said} {said:?}").contains("cus"), "{said}");
            world.still_waits();
            fails(&world.stripe, None);
            assert_eq!(world.looks(), Some(500), "asked about again");
            world.is_credited_once(500);
        }
    }
}

/// Answered while somebody else holds both teams' locks: it waits for neither, so it holds neither.
#[test]
fn takes_no_lock_to_ask_for_invoices() {
    let world = World::new();
    let referral = world.refers("hubot");
    world.pays_for_a_plan("hubot", Some("FIRSTMONTH"));
    let _held = ["octocat", "hubot"].map(|login| block_on(world.billing.lock_billing(&team(login))).unwrap());
    let rewards = world.rewards();
    let looked = pin!(rewards.look(&referral)).poll(&mut Context::from_waker(Waker::noop()));
    assert_eq!(looked, Poll::Ready(Ok(None)));
}
