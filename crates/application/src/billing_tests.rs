use weft_adapter_fakes::{
    FakeStripe, ManualClock, MemoryActivity, MemoryBilling, MemoryClouds, MemoryDeployments, MemoryProjects,
    MemoryServers, PLAN_PRICE, SequentialIds,
};
use weft_domain::{
    AgentReport, PriceTiers, Project, ProjectId, RepoRef, ServerConnection, ServerId, SshTarget, Tier,
    Timestamp,
};
use weft_ports::{ActivityStore, ProjectStore};
use weft_testkit::block_on;

use super::*;
use crate::billing_pass::{Passed, Rereads};
use crate::billing_stripe::{Checkout, Prompt};
use crate::deployments::Deployments;
use weft_domain::BuildEnd;

struct World {
    team: TeamId,
    store: MemoryBilling,
    stripe: FakeStripe,
    servers: MemoryServers,
    clouds: MemoryClouds,
    projects: MemoryProjects,
    deployments: MemoryDeployments,
    activity: MemoryActivity,
    clock: ManualClock,
    ids: SequentialIds,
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
    fn new() -> Self {
        Self {
            team: TeamId::first(),
            store: MemoryBilling::default(),
            stripe: FakeStripe::default(),
            servers: MemoryServers::default(),
            clouds: MemoryClouds::default(),
            projects: MemoryProjects::default(),
            deployments: MemoryDeployments::default(),
            activity: MemoryActivity::default(),
            clock: ManualClock::at(1_000_000),
            ids: SequentialIds::default(),
        }
    }

    fn plan(&self) -> Plan<'_> {
        Billing {
            store: &self.store,
            stripe: &self.stripe,
            servers: &self.servers,
            clouds: &self.clouds,
            projects: &self.projects,
            deployments: &self.deployments,
            activity: &self.activity,
            clock: &self.clock,
            price: PLAN_PRICE,
            return_url: "https://weft.test/team",
            paid_url: "https://weft.test/team?paid",
        }
    }

    fn call_in(&self, server: &str) {
        let report = AgentReport::new("0.1.0", Some(4096));
        let id = ServerId::parse(server).unwrap();
        block_on(self.servers.seen(&id, &self.team, &report, self.clock.now())).unwrap();
    }

    fn project(&self, id: &str, name: &str) -> Project {
        let project = Project {
            id: ProjectId::parse(id).unwrap(),
            team: self.team.clone(),
            name: weft_domain::ProjectSlug::parse(name).unwrap(),
            repo: RepoRef::parse("acme/shop").unwrap(),
            root: None,
            access: weft_domain::AccessPolicy::default(),
            freeze: weft_domain::FreezePolicy::default(),
            memory: weft_domain::MemoryFigures::default(),
            firewall: weft_domain::Firewall::default(),
            production_branch: "main".to_owned(),
            branch_previews_enabled: true,
            auto_deploy: true,
            worker_only: false,
            uptime_alerts_enabled: true,
            uptime_recovery_alerts: true,
            downtime_alert_delay_seconds: None,
            pause_alerts_during_deploy: None,
            imported_from: None,
            stopped: None,
            build: Default::default(),
            created_at: Timestamp::from_millis(0),
        };
        block_on(self.projects.create(project.clone())).unwrap();
        project
    }

    /// The team's first app, built and live.
    fn live(&self) {
        let project = self.project("prj_1", "shop");
        let deployments = Deployments { store: &self.deployments, ids: &self.ids, clock: &self.clock };
        let revision = block_on(deployments.start(&project, "main", None)).unwrap();
        block_on(deployments.finish(&project.id, &revision.id, BuildEnd::Ready, Vec::new(), None, None))
            .unwrap();
    }

    fn checkout(&self) -> Result<Checkout, PlanError> {
        block_on(self.plan().checkout(&self.team, None))
    }

    /// The session the team was last given.
    fn session(&self) -> String {
        block_on(self.plan().billing(&self.team)).unwrap().checkout.unwrap()
    }

    /// The person pays at the team's checkout link, and Stripe tells the webhook.
    fn pay(&self) {
        let session = self.session();
        self.stripe.pay(&session);
        block_on(self.plan().prompt(&Prompt::Session(session))).unwrap();
    }

    fn subscription(&self) -> String {
        block_on(self.plan().billing(&self.team)).unwrap().subscription.unwrap()
    }

    /// Stripe moves the team's subscription to `status` and tells the webhook.
    fn stripe_moves(&self, status: &str) -> Option<crate::billing_stripe::Kept> {
        let subscription = self.subscription();
        self.stripe.set_status(&subscription, status);
        block_on(self.plan().prompt(&Prompt::Subscription(subscription))).unwrap()
    }

    /// The half-minute pass, by a control plane that has just started.
    fn pass(&self) -> Vec<(TeamId, Result<Passed, PlanError>)> {
        block_on(self.plan().pass(&mut Rereads::default())).unwrap()
    }

    fn standing(&self) -> PlanStanding {
        block_on(self.plan().billing(&self.team)).unwrap().standing
    }

    fn logged(&self) -> Vec<String> {
        block_on(self.activity.recent(&self.team, 50)).unwrap().into_iter().map(|a| a.what).collect()
    }
}

#[test]
fn no_card_until_the_first_app_is_live() {
    let world = World::new();
    assert_eq!(block_on(world.plan().may_build(&world.team)), Ok(()));
    world.live();
    let refused = block_on(world.plan().may_build(&world.team));
    assert_eq!(refused, Err(PlanError::NeedsPlan(NeedsPlan::FirstAppLive)));
    let shown = block_on(world.plan().show(&world.team)).unwrap();
    assert_eq!(
        (shown.billing.standing, shown.may_deploy),
        (PlanStanding::None, Err(NeedsPlan::FirstAppLive))
    );
}

#[test]
fn a_third_server_needs_the_plan_counting_those_on_their_way() {
    let world = World::new();
    world.call_in("srv_a");
    assert!(block_on(world.plan().may_add_server(&world.team)).is_ok());
    let target = SshTarget::parse("203.0.113.9", None, None).unwrap();
    let connection = ServerConnection {
        id: ServerId::parse("srv_b").unwrap(),
        team: world.team.clone(),
        target,
        key: None,
        host_key: None,
        keep_key: true,
        key_mark: 0,
        created_at: Timestamp::from_millis(0),
    };
    block_on(world.servers.connect(connection, None)).unwrap().unwrap();
    let refused = block_on(world.plan().may_add_server(&world.team));
    assert_eq!(refused, Err(PlanError::NeedsPlan(NeedsPlan::ThirdServer)), "one connected, one on its way");
    assert_eq!(block_on(world.plan().connected(&world.team)), Ok(1), "only one is billed yet");
}

#[test]
fn paying_at_the_checkout_link_puts_the_plan_on_and_says_so_once() {
    let world = World::new();
    world.live();
    world.call_in("srv_a");
    let Ok(Checkout::Pay(url)) = world.checkout() else { panic!("a link to pay at") };
    assert!(url.starts_with("https://checkout.stripe.test/"), "{url}");
    world.pay();
    world.pay();
    assert_eq!(world.standing(), PlanStanding::Active);
    assert_eq!(block_on(world.plan().may_build(&world.team)), Ok(()));
    assert_eq!(world.logged(), ["plan on: 1 server, $5.00 a month"], "a repeated event logs nothing more");
    let shown = block_on(world.plan().show(&world.team)).unwrap();
    assert_eq!((shown.servers, shown.monthly.words()), (1, "$5.00".to_owned()));
}

#[test]
fn asking_twice_gives_the_same_link_and_one_session() {
    let world = World::new();
    let first = world.checkout().unwrap();
    assert_eq!(world.checkout().unwrap(), first);
    assert_eq!(world.stripe.sessions_for(&world.team).len(), 1);
}

#[test]
fn a_session_paid_before_its_event_arrived_is_found_at_the_next_checkout() {
    let world = World::new();
    world.checkout().unwrap();
    let asked = world.stripe.asked_for(&world.session()).unwrap();
    assert_eq!(
        (asked.success_url.as_str(), asked.cancel_url.as_str()),
        ("https://weft.test/team?paid", "https://weft.test/team"),
        "paying sends the person where the dashboard asks at once"
    );
    world.stripe.pay(&world.session());
    assert_eq!(world.checkout(), Ok(Checkout::On));
    assert_eq!(world.standing(), PlanStanding::Active);
    assert_eq!(world.checkout(), Err(PlanError::AlreadyOn));
    assert_eq!(world.stripe.subscriptions_for(&world.team).len(), 1);
}

/// One person has the first link open as another asks with a promotion code: each link paid at would be a plan.
#[test]
fn a_promotion_code_ends_the_link_given_before_so_a_team_never_pays_twice() {
    let world = World::new();
    world.checkout().unwrap();
    let first = world.session();
    let Ok(Checkout::Pay(_)) = block_on(world.plan().checkout(&world.team, Some("FIRSTMONTH"))) else {
        panic!("a link to pay at")
    };
    let second = world.session();
    assert_ne!(second, first, "a code goes on a session as it is made");
    world.stripe.pay(&first);
    world.stripe.pay(&second);
    let paid = world.stripe.subscriptions_for(&world.team);
    assert_eq!(paid.len(), 1, "the first link is paid at no more: {paid:?}");
    assert_eq!(paid[0].discounts.len(), 1);
}

#[test]
fn a_mistyped_code_leaves_the_link_given_before_to_pay_at() {
    let world = World::new();
    world.checkout().unwrap();
    let first = world.session();
    let refused = block_on(world.plan().checkout(&world.team, Some("INVALID")));
    assert!(matches!(refused, Err(PlanError::Refused(_))), "{refused:?}");
    assert_eq!(world.session(), first);
    world.stripe.pay(&first);
    assert_eq!(world.checkout(), Ok(Checkout::On));
}

/// Sold twice before links were ended, or by hand at Stripe.
#[test]
fn a_second_plan_paid_for_is_said_to_the_team_and_replaces_nothing() {
    let world = World::new();
    world.checkout().unwrap();
    world.pay();
    let on = world.subscription();
    let asked = world.stripe.asked_for(&world.session()).unwrap();
    let second = block_on(world.stripe.start_checkout(&asked)).unwrap().id;
    world.stripe.pay(&second);
    assert_eq!(block_on(world.plan().prompt(&Prompt::Session(second))).unwrap(), None);
    assert_eq!(world.subscription(), on);
    let said = world.logged();
    assert!(said.iter().any(|what| what.starts_with("a second plan is being paid for")), "{said:?}");
}

#[test]
fn a_new_link_once_the_last_one_ran_out() {
    let world = World::new();
    let first = world.checkout().unwrap();
    world.stripe.expire(&world.session());
    assert_ne!(world.checkout().unwrap(), first);
}

#[test]
fn a_late_word_of_an_ended_plan_never_replaces_the_plan_that_followed_it() {
    let world = World::new();
    world.checkout().unwrap();
    world.pay();
    let first = world.subscription();
    world.stripe_moves("canceled");
    assert_eq!(world.standing(), PlanStanding::Lapsed);
    world.checkout().unwrap();
    world.pay();
    assert_ne!(world.subscription(), first);
    let late = block_on(world.plan().prompt(&Prompt::Subscription(first))).unwrap();
    assert_eq!(late, None, "ignored");
    assert_eq!(world.standing(), PlanStanding::Active);
}

#[test]
fn a_prompt_stores_what_stripe_says_now_not_what_the_event_said() {
    let world = World::new();
    world.checkout().unwrap();
    world.pay();
    // The `past_due` event from before the plan was paid arrives now: Stripe says active.
    let kept = block_on(world.plan().prompt(&Prompt::Subscription(world.subscription()))).unwrap();
    assert_eq!(kept.map(|k| k.billing.standing), Some(PlanStanding::Active));
}

#[test]
fn a_declined_card_keeps_the_plan_on_and_a_lapsed_one_refuses_new_builds() {
    let world = World::new();
    world.live();
    world.checkout().unwrap();
    world.pay();
    assert_eq!(world.stripe_moves("past_due").and_then(|k| k.moved), Some(PlanMoved::Declined));
    assert_eq!(block_on(world.plan().may_build(&world.team)), Ok(()));
    assert_eq!(world.stripe_moves("canceled").and_then(|k| k.moved), Some(PlanMoved::Lapsed));
    let refused = block_on(world.plan().may_build(&world.team));
    assert_eq!(refused, Err(PlanError::NeedsPlan(NeedsPlan::Lapsed)));
    assert_eq!(
        block_on(world.plan().may_add_server(&world.team)),
        Err(PlanError::NeedsPlan(NeedsPlan::Lapsed))
    );
}

#[test]
fn an_unpaid_plan_is_cancelled_before_a_new_checkout_so_a_team_never_pays_twice() {
    for may_be_paid_yet in ["unpaid", "paused"] {
        let world = World::new();
        world.checkout().unwrap();
        world.pay();
        let unpaid = world.subscription();
        world.stripe_moves(may_be_paid_yet);
        world.checkout().unwrap();
        let statuses: Vec<(String, String)> =
            world.stripe.subscriptions_for(&world.team).into_iter().map(|s| (s.id, s.status)).collect();
        assert_eq!(statuses, [(unpaid, "canceled".to_owned())], "{may_be_paid_yet}");
    }
}

#[test]
fn the_quantity_follows_the_servers_and_stripe_prorates() {
    let world = World::new();
    world.call_in("srv_a");
    world.checkout().unwrap();
    world.pay();
    assert_eq!(world.pass(), [], "1 server, quantity 1");
    world.call_in("srv_b");
    world.call_in("srv_c");
    let set = world.pass();
    assert_eq!(set, [(world.team.clone(), Ok(Passed { quantity: Some(3), moved: None }))]);
    let at_stripe = world.stripe.subscriptions_for(&world.team);
    assert_eq!(at_stripe.iter().map(|s| s.quantity).collect::<Vec<_>>(), [3]);
    assert_eq!(block_on(world.plan().show(&world.team)).unwrap().monthly.words(), "$8.00");
    assert_eq!(world.pass(), [], "set once");
}

#[test]
fn the_portal_is_for_a_team_with_a_plan() {
    let world = World::new();
    assert_eq!(block_on(world.plan().portal(&world.team)), Err(PlanError::NoPlan));
    world.checkout().unwrap();
    world.pay();
    assert!(block_on(world.plan().portal(&world.team)).unwrap().starts_with("https://billing.stripe.test/"));
}

#[test]
fn a_checkout_is_refused_when_the_price_is_not_the_plan() {
    let world = World::new();
    world.stripe.price_is(PriceTiers {
        graduated: false,
        tiers: vec![Tier { up_to: None, flat_cents: 0, unit_cents: 500 }],
        ..PriceTiers::plan()
    });
    assert!(matches!(world.checkout(), Err(PlanError::Refused(why)) if why.contains("is not the plan")));
    assert_eq!(world.stripe.sessions_for(&world.team), []);
}

#[test]
fn says_what_a_month_costs_in_words() {
    use crate::billing_stripe::plan_words;
    assert_eq!(plan_words(1), "1 server, $5.00 a month");
    assert_eq!(plan_words(3), "3 servers, $8.00 a month");
}

#[path = "billing_discount_tests.rs"]
mod discounts;
#[path = "free_gate_tests.rs"]
mod free_gate;
#[path = "billing_holding_tests.rs"]
mod holding;
#[path = "billing_standing_tests.rs"]
mod standing;
