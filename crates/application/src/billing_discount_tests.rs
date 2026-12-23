//! What the plan shows of a subscription's discounts: what a month costs after them, read from Stripe when the plan
//! is read and kept with the team's billing.

use super::*;

fn percent_off(hundredths: u32, duration: &str, ends_at: Option<u64>) -> weft_domain::Discount {
    weft_domain::Discount {
        name: None,
        percent_off: Some(hundredths),
        amount_off: None,
        currency: None,
        duration: duration.to_owned(),
        duration_in_months: None,
        ends_at: ends_at.map(Timestamp::from_millis),
    }
}

/// A team on a plan with `servers` connected, whose subscription Stripe discounted by `discounts` after the
/// plan was stored (so what is kept has none yet, as a subscription from before discounts were kept).
fn on_a_discounted_plan(servers: usize, discounts: Vec<weft_domain::Discount>) -> World {
    let world = World::new();
    world.checkout().unwrap();
    world.pay();
    for n in 0..servers {
        world.call_in(&format!("srv_{n}"));
    }
    let subscription = world.subscription();
    world.stripe.set_discounts(&subscription, discounts);
    world
}

#[test]
fn the_plan_shows_what_a_month_costs_after_the_subscriptions_discounts_read_from_stripe() {
    use weft_ports::BillingStore;
    // EARLY25: 80% off forever.
    let world = on_a_discounted_plan(2, vec![percent_off(8_000, "forever", None)]);
    let shown = block_on(world.plan().show(&world.team)).unwrap();
    assert_eq!((shown.servers, shown.monthly.words()), (2, "$1.00".to_owned()));
    assert_eq!(shown.discounts.len(), 1);
    let kept = block_on(world.store.billing(&world.team)).unwrap().unwrap();
    assert_eq!(kept.discounts, shown.discounts, "read from Stripe and kept");

    let world = on_a_discounted_plan(3, vec![percent_off(8_000, "forever", None)]);
    let shown = block_on(world.plan().show(&world.team)).unwrap();
    assert_eq!((shown.servers, shown.monthly.words()), (3, "$1.60".to_owned()));

    // AdminRemix: 100% off forever.
    for servers in [2, 3] {
        let world = on_a_discounted_plan(servers, vec![percent_off(10_000, "forever", None)]);
        let shown = block_on(world.plan().show(&world.team)).unwrap();
        assert_eq!(shown.monthly.words(), "$0.00");
    }

    // Undiscounted.
    let world = on_a_discounted_plan(3, Vec::new());
    let shown = block_on(world.plan().show(&world.team)).unwrap();
    assert_eq!(shown.monthly.words(), "$8.00");
    assert!(shown.discounts.is_empty());
}

#[test]
fn a_discount_removed_or_ended_at_stripe_stops_counting_on_the_next_read() {
    let world = on_a_discounted_plan(2, vec![percent_off(8_000, "forever", None)]);
    assert_eq!(block_on(world.plan().show(&world.team)).unwrap().monthly.words(), "$1.00");
    let subscription = world.subscription();
    world.stripe.set_discounts(&subscription, Vec::new());
    let shown = block_on(world.plan().show(&world.team)).unwrap();
    assert_eq!(shown.monthly.words(), "$5.00");
    assert!(shown.discounts.is_empty());

    // Kept, but past its end: not counted, and not said.
    let world = on_a_discounted_plan(2, vec![percent_off(5_000, "repeating", Some(999_999))]);
    let shown = block_on(world.plan().show(&world.team)).unwrap();
    assert_eq!(shown.monthly.words(), "$5.00");
    assert!(shown.discounts.is_empty());
}

#[test]
fn a_checkout_with_a_forever_promo_code_keeps_its_discount_from_the_webhook() {
    let world = World::new();
    block_on(world.plan().checkout(&world.team, Some("ADMINREMIX"))).unwrap();
    world.pay();
    let kept = block_on(world.plan().billing(&world.team)).unwrap();
    assert_eq!(kept.discounts.len(), 1);
    assert_eq!(block_on(world.plan().show(&world.team)).unwrap().monthly.words(), "$0.00");
}

/// What the activity log says once a team with one server has paid at a link with the promotion code `code`.
fn logged_after_paying_with(code: &str) -> Vec<String> {
    let world = World::new();
    world.call_in("srv_a");
    block_on(world.plan().checkout(&world.team, Some(code))).unwrap();
    world.pay();
    world.logged()
}

#[test]
fn the_activity_log_names_the_price_after_a_promotion_code() {
    assert_eq!(logged_after_paying_with("TWOOFF"), ["plan on: 1 server, $3.00 a month ($2.00 off forever)"]);
    assert_eq!(logged_after_paying_with("EARLY25"), ["plan on: 1 server, $1.00 a month (80% off forever)"]);
}

#[test]
fn the_activity_log_says_nothing_of_a_discount_that_has_ended() {
    let world = World::new();
    world.call_in("srv_a");
    world.checkout().unwrap();
    let session = world.session();
    world.stripe.pay(&session);
    let subscription = world.stripe.subscriptions_for(&world.team).remove(0).id;
    world.stripe.set_discounts(&subscription, vec![percent_off(5_000, "repeating", Some(999_999))]);
    block_on(world.plan().prompt(&Prompt::Session(session))).unwrap();
    assert_eq!(world.logged(), ["plan on: 1 server, $5.00 a month"]);
}

#[test]
fn says_what_a_month_costs_after_discounts_in_words() {
    use crate::billing_stripe::plan_words_discounted;
    assert_eq!(
        plan_words_discounted(2, &[percent_off(8_000, "forever", None)]),
        "2 servers, $1.00 a month (80% off forever)"
    );
    assert_eq!(
        plan_words_discounted(2, &[percent_off(10_000, "forever", None)]),
        "2 servers, $0.00 a month (100% off forever)"
    );
    assert_eq!(
        plan_words_discounted(3, &[percent_off(8_000, "forever", None)]),
        "3 servers, $1.60 a month (80% off forever)"
    );
}
