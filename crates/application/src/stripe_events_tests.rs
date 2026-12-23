use std::future::Future;
use std::pin::pin;
use std::task::{Context, Waker};
use std::time::Duration;

use weft_adapter_fakes::{
    FakeStripe, ManualClock, MemoryActivity, MemoryBilling, MemoryClouds, MemoryDeployments, MemoryProjects,
    MemoryReferrals, MemoryServers, PLAN_PRICE, SequentialIds, TestTokens,
};
use weft_domain::{GitHubLogin, PlanStanding, TeamId};
use weft_testkit::block_on;

use super::*;
use crate::referrals::Referrals;

#[derive(Default)]
struct World {
    store: MemoryBilling,
    stripe: FakeStripe,
    servers: MemoryServers,
    clouds: MemoryClouds,
    projects: MemoryProjects,
    deployments: MemoryDeployments,
    activity: MemoryActivity,
    referrals: MemoryReferrals,
}

type Plan<'a> = Billing<
    'a,
    MemoryBilling,
    FakeStripe,
    MemoryServers,
    MemoryClouds,
    MemoryProjects,
    MemoryDeployments,
    MemoryActivity,
    ManualClock,
>;

impl World {
    fn plan<'a>(&'a self, clock: &'a ManualClock) -> Plan<'a> {
        Billing {
            store: &self.store,
            stripe: &self.stripe,
            servers: &self.servers,
            clouds: &self.clouds,
            projects: &self.projects,
            deployments: &self.deployments,
            activity: &self.activity,
            clock,
            price: PLAN_PRICE,
            return_url: "https://weft.test/team",
            paid_url: "https://weft.test/team?paid",
        }
    }

    fn rewards<'a>(
        &'a self,
        clock: &'a ManualClock,
    ) -> ReferralRewards<'a, MemoryReferrals, MemoryBilling, FakeStripe, ManualClock> {
        ReferralRewards { referrals: &self.referrals, billing: &self.store, stripe: &self.stripe, clock }
    }

    /// The first team, which octocat referred, pays for the plan at Stripe: its subscription.
    fn paid(&self, clock: &ManualClock) -> String {
        let (tokens, ids) = (TestTokens::default(), SequentialIds::default());
        let referrals = Referrals { store: &self.referrals, tokens: &tokens, ids: &ids, clock };
        let code = block_on(referrals.ensure_code(&GitHubLogin::parse("octocat").unwrap())).unwrap().code;
        let hubot = GitHubLogin::parse("hubot").unwrap();
        block_on(referrals.attribute(Some(&code), &hubot, &TeamId::first())).unwrap().unwrap();
        block_on(self.plan(clock).checkout(&TeamId::first(), None)).unwrap();
        self.stripe.pay(&self.stripe.sessions_for(&TeamId::first()).remove(0).id);
        self.stripe.subscriptions_for(&TeamId::first()).remove(0).id
    }

    fn told(&self) -> usize {
        let told = block_on(self.activity.recent(&TeamId::first(), 100)).unwrap();
        told.iter().filter(|entry| entry.by == "stripe").count()
    }
}

fn event(id: &str, about: StripeObject, object: &str, subscription: Option<&str>) -> StripeEvent {
    StripeEvent {
        id: id.to_owned(),
        kind: "of.a.test".to_owned(),
        about,
        object: object.to_owned(),
        subscription: subscription.map(str::to_owned),
        customer: None,
        amount_paid: 500,
    }
}

/// `AcceptedIsHandled` and `SaidOnce` of `specs/tla/PlanStanding.tla`: a control plane that has an event stops at each
/// step it waits at, before or after it did what the event was sent for, and another takes it up again.
#[test]
fn an_event_whose_control_plane_stopped_at_any_step_is_handled_by_the_next_and_counts_once() {
    for steps in 0..6 {
        let (world, clock) = (World::default(), ManualClock::at(1_000_000));
        let subscription = world.paid(&clock);
        world.stripe.takes_its_time();
        let (plan, rewards) = (world.plan(&clock), world.rewards(&clock));
        for event in [
            event("evt_1", StripeObject::Subscription, &subscription, None),
            event("evt_2", StripeObject::Invoice, "in_1", Some(&subscription)),
        ] {
            block_on(plan.accept(&event)).unwrap();
        }
        while let Some(taken) = block_on(plan.take()).unwrap() {
            let mut stopped = pin!(plan.handle(&taken.event, &rewards));
            let mut cx = Context::from_waker(Waker::noop());
            for _ in 0..steps {
                if stopped.as_mut().poll(&mut cx).is_ready() {
                    break;
                }
            }
        }
        assert_eq!(world.store.events_waiting(), ["evt_1", "evt_2"], "neither was noted as handled");
        clock.advance(STRIPE_EVENT_LEASE + Duration::from_secs(1));
        while let Some(taken) = block_on(plan.take()).unwrap() {
            assert_eq!(taken.tries, 2);
            block_on(plan.handle(&taken.event, &rewards)).unwrap();
            block_on(plan.end(&taken, true)).unwrap();
        }
        assert_eq!(world.store.events_waiting(), [""; 0], "stopped after {steps}");
        assert_eq!(block_on(plan.billing(&TeamId::first())).unwrap().standing, PlanStanding::Active);
        assert_eq!((world.told(), world.stripe.balance_credits().len()), (1, 1), "stopped after {steps}");
    }
}

#[test]
fn why_an_event_was_not_handled_names_no_customer() {
    let words = "No such customer: 'cus_ann'".to_owned();
    for (why, said) in [
        (PlanError::Busy.into(), NotHandled::Busy),
        (PlanError::Unavailable(words.clone()).into(), NotHandled::Unavailable),
        (PlanError::Unreachable(words.clone()).into(), NotHandled::Unreachable),
        (PlanError::Refused(words.clone()).into(), NotHandled::Refused),
        (ReferralError::Busy.into(), NotHandled::Busy),
        (ReferralError::BillingStore(words.clone()).into(), NotHandled::Unavailable),
        (ReferralError::Billing(BillingError::Unreachable(words.clone())).into(), NotHandled::Unreachable),
        (ReferralError::Billing(BillingError::NoCustomer(words)).into(), NotHandled::Refused),
    ] as [(NotHandled, NotHandled); 8]
    {
        assert_eq!(why, said);
        assert!(!why.to_string().contains("cus_ann"), "{why}");
    }
}
