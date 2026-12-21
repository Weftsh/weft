//! What Stripe says of a plan, taken as it says it: a word Weft does not know changes nothing it knew.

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
