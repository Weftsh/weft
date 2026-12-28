//! What Stripe says of a plan, taken as it says it: a word Weft does not know changes nothing it knew, and one whose
//! event never arrived is found all the same.

use std::time::Duration;

use super::*;

#[test]
fn a_status_stripe_adds_later_stops_no_team_that_pays() {
    let world = World::new();
    world.live();
    world.checkout().unwrap();
    world.pay();
    let subscription = world.subscription();
    world.stripe.set_status(&subscription, "a_status_stripe_adds_later");
    let prompted = block_on(world.plan().prompt(&Prompt::Subscription(subscription)));
    assert!(matches!(&prompted, Err(PlanError::Refused(why)) if why.contains("a_status_stripe_adds_later")));
    assert_eq!(world.standing(), PlanStanding::Active, "what it knew before stands");
    assert_eq!(block_on(world.plan().may_build(&world.team)), Ok(()));
}

#[test]
fn a_status_stripe_adds_later_is_never_paid_beside() {
    let world = World::new();
    world.checkout().unwrap();
    world.pay();
    let subscription = world.subscription();
    world.stripe_moves("canceled");
    world.stripe.set_status(&subscription, "a_status_stripe_adds_later");
    assert!(
        matches!(world.checkout(), Err(PlanError::Refused(_))),
        "no second plan while the first may be paid"
    );
    assert_eq!(world.stripe.sessions_for(&world.team).len(), 1);
}

/// A team on the plan that Stripe then moved to `status`, with the event lost: a webhook secret changed on one side, an
/// endpoint not sent that event, an outage longer than Stripe's retries.
fn moved_with_no_event(status: &str) -> World {
    let world = World::new();
    world.live();
    world.call_in("srv_a");
    world.checkout().unwrap();
    world.pay();
    world.stripe.set_status(&world.subscription(), status);
    assert_eq!(world.standing(), PlanStanding::Active, "no event came");
    world
}

const LAPSED: &str = "plan lapsed: new deploys and servers wait for a card";

/// Of a prompt that moves the plan to `standing` while its entry cannot be written, `StepToldMC.must-fail-split.cfg`: the
/// plan is as before, and the same prompt again saves it and writes `says`, once.
fn waits_for_its_entry(world: &World, prompt: &Prompt, standing: PlanStanding, says: &str) {
    let kept = || block_on(world.plan().billing(&world.team)).unwrap();
    let (before, logged) = (kept(), world.logged());
    world.activity.refuse_for(&world.team);
    let refused = block_on(world.plan().prompt(prompt));
    assert!(matches!(refused, Err(PlanError::Unavailable(_))), "to be handled again: {refused:?}");
    assert_eq!((kept(), world.logged()), (before, logged.clone()));
    world.activity.refuse_for(&TeamId::parse("team_other").unwrap());
    for _ in 0..2 {
        block_on(world.plan().prompt(prompt)).unwrap();
        assert_eq!(kept().standing, standing);
        assert_eq!(world.logged(), [&[says.to_owned()], logged.as_slice()].concat());
    }
}

#[test]
fn a_plan_starts_once_the_log_can_say_so() {
    let world = World::new();
    world.checkout().unwrap();
    world.stripe.pay(&world.session());
    let paid = Prompt::Session(world.session());
    waits_for_its_entry(&world, &paid, PlanStanding::Active, "plan on: 1 server, $5.00 a month");
}

#[test]
fn a_plan_lapses_once_the_log_can_say_so() {
    let world = moved_with_no_event("canceled");
    let ended = Prompt::Subscription(world.subscription());
    waits_for_its_entry(&world, &ended, PlanStanding::Lapsed, LAPSED);
}

#[test]
fn a_plan_that_ended_with_its_event_lost_reads_as_lapsed_when_a_person_looks() {
    let world = moved_with_no_event("canceled");
    let shown = block_on(world.plan().show(&world.team)).unwrap();
    assert_eq!((shown.billing.standing, shown.moved), (PlanStanding::Lapsed, Some(PlanMoved::Lapsed)));
    assert_eq!(shown.may_deploy, Err(NeedsPlan::Lapsed));
    assert_eq!(block_on(world.plan().may_build(&world.team)), Err(PlanError::NeedsPlan(NeedsPlan::Lapsed)));
    assert_eq!(world.logged()[0], LAPSED, "as the event would have said it");
    // The event arrives after all: nothing more to say.
    assert_eq!(world.stripe_moves("canceled").unwrap().moved, None);
    assert_eq!(world.logged().iter().filter(|what| *what == LAPSED).count(), 1);
}

#[test]
fn a_declined_card_and_the_next_period_show_with_their_events_lost_too() {
    let world = moved_with_no_event("past_due");
    let end = Timestamp::from_millis(9_000_000);
    world.stripe.set_period_end(&world.subscription(), end);
    let shown = block_on(world.plan().show(&world.team)).unwrap();
    assert_eq!((shown.billing.standing, shown.billing.period_end), (PlanStanding::PastDue, Some(end)));
    assert_eq!(shown.may_deploy, Ok(()), "still on, while Stripe tries the card again");
}

/// Stripe takes no quantity for a plan that ended: asked every half minute, it refused every half minute.
#[test]
fn a_plan_that_ended_with_its_event_lost_is_found_as_its_servers_change() {
    let world = moved_with_no_event("active");
    let mut reads = Rereads::default();
    assert_eq!(block_on(world.plan().pass(&mut reads)).unwrap(), [], "read now, and not again for a day");
    world.stripe.set_status(&world.subscription(), "canceled");
    world.call_in("srv_b");
    assert_eq!(
        block_on(world.plan().pass(&mut reads)).unwrap(),
        [(world.team.clone(), Ok(Passed { quantity: None, moved: Some(PlanMoved::Lapsed) }))]
    );
    assert_eq!(world.standing(), PlanStanding::Lapsed);
    assert_eq!(block_on(world.plan().pass(&mut reads)).unwrap(), [], "and nothing is asked of Stripe again");
}

/// A plan whose period ended with no word of the next is read again, and no more than once a day.
#[test]
fn a_plan_past_its_period_is_read_again_once_a_day() {
    let world = World::new();
    world.call_in("srv_a");
    world.checkout().unwrap();
    let hour = Duration::from_secs(3600);
    let end = world.clock.now().plus(hour * 2);
    world.stripe.pay(&world.session());
    let subscription = world.stripe.subscriptions_for(&world.team)[0].id.clone();
    world.stripe.set_period_end(&subscription, end);
    block_on(world.plan().prompt(&Prompt::Subscription(subscription.clone()))).unwrap();
    world.stripe.set_status(&subscription, "canceled");
    let mut reads = Rereads::default();
    let mut looks = |after: Duration| {
        world.clock.advance(after);
        block_on(world.plan().pass(&mut reads)).unwrap();
        world.standing()
    };
    assert_eq!(looks(hour), PlanStanding::Active, "paid until its period ends");
    assert_eq!(looks(hour), PlanStanding::Lapsed, "read again once it had");

    // On again with no event, and off again: the next look is a day after the last.
    world.stripe.set_status(&subscription, "active");
    block_on(world.plan().prompt(&Prompt::Subscription(subscription.clone()))).unwrap();
    world.stripe.set_status(&subscription, "canceled");
    assert_eq!(looks(hour * 23), PlanStanding::Active, "read within the day");
    assert_eq!(looks(hour), PlanStanding::Lapsed);
}

#[test]
fn a_team_whose_plan_ended_with_its_event_lost_can_pay_again() {
    let world = moved_with_no_event("canceled");
    assert!(matches!(world.checkout(), Ok(Checkout::Pay(_))), "a link to pay at, not a plan it is not on");
    world.pay();
    assert_eq!(world.standing(), PlanStanding::Active);
    let live = world.stripe.subscriptions_for(&world.team).iter().filter(|s| s.status == "active").count();
    assert_eq!(live, 1, "one plan is paid for");
}

/// A wrong key for a minute, or Stripe unable to say, must not lapse every team that looks.
#[test]
fn a_plan_stripe_cannot_speak_of_stands_as_it_was() {
    let world = moved_with_no_event("a_status_stripe_adds_later");
    let shown = block_on(world.plan().show(&world.team)).unwrap();
    assert_eq!((shown.billing.standing, shown.moved), (PlanStanding::Active, None));
    assert_eq!(world.checkout(), Err(PlanError::AlreadyOn));
    let subscription = world.subscription();
    world.stripe.forget(&subscription);
    assert_eq!(block_on(world.plan().show(&world.team)).unwrap().billing.standing, PlanStanding::Active);
    assert!(matches!(world.pass().as_slice(), [(_, Err(PlanError::Refused(_)))]), "said in the log");
    assert_eq!(world.standing(), PlanStanding::Active);
}

/// The operator moved from test keys to live ones, or deleted a customer in Stripe's dashboard. The plan is off, and
/// nothing Weft kept of it is there: it is no reason to refuse a team that wants to pay.
#[test]
fn a_team_stripe_knows_nothing_of_any_more_can_pay_again() {
    let world = World::new();
    world.live();
    world.checkout().unwrap();
    world.pay();
    world.stripe_moves("canceled");
    let before = block_on(world.plan().billing(&world.team)).unwrap();
    let customer = before.customer.clone().unwrap();
    world.stripe.forget(&world.session());
    world.stripe.forget(&world.subscription());
    world.stripe.delete_customer(&customer);

    assert!(matches!(world.checkout(), Ok(Checkout::Pay(_))));
    assert_eq!(world.stripe.asked_for(&world.session()).unwrap().customer, None, "a new one as it is paid");
    world.pay();
    let paid = block_on(world.plan().billing(&world.team)).unwrap();
    assert_eq!(paid.standing, PlanStanding::Active);
    assert!(paid.customer.is_some() && paid.customer != before.customer, "{paid:?}");
}

/// A referral's credit gave the team another customer. The plan that ended with the old one still names it.
#[test]
fn a_late_word_of_an_ended_plan_brings_back_no_customer_that_is_gone() {
    let world = World::new();
    world.checkout().unwrap();
    world.pay();
    world.stripe_moves("canceled");
    let mut kept = block_on(world.plan().billing(&world.team)).unwrap();
    kept.customer = Some("cus_credited".to_owned());
    block_on(weft_testkit::billing_store::save(&world.store, &kept));
    world.stripe_moves("canceled");
    let customer = block_on(world.plan().billing(&world.team)).unwrap().customer;
    assert_eq!(customer.as_deref(), Some("cus_credited"));
}

#[path = "billing_pass_tests.rs"]
mod pass;
