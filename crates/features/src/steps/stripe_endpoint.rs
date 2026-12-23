//! `billing.feature`: which events Stripe sends Weft, as the control plane reads it back from Stripe's own list of
//! webhook endpoints. The Stripe in memory is `billing.rs`'s.

use std::collections::BTreeSet;

use cucumber::{given, then, when};
use weft_adapter_fakes::EndpointKey;
use weft_control_plane::billing::STRIPE_EVENTS;

use super::billing::stripe;
use crate::world::Weft;

/// `text` with the address Stripe must send to for `{webhook}`, and every event it must send for `{all}`.
fn filled(world: &Weft, text: &str) -> String {
    let api = world.api.as_ref().expect("the control plane is not running");
    text.replace("{webhook}", &format!("{api}/v1/webhooks/stripe"))
        .replace("{all}", &STRIPE_EVENTS.join(", "))
}

/// The events of `all`, `all but <events>` or the events themselves.
fn events(sent: &str) -> BTreeSet<String> {
    let Some(rest) = sent.strip_prefix("all") else {
        return sent.split(", ").map(str::to_owned).collect();
    };
    let left_out: Vec<&str> =
        rest.strip_prefix(" but ").map(|out| out.split(", ").collect()).unwrap_or_default();
    STRIPE_EVENTS.into_iter().filter(|event| !left_out.contains(event)).map(str::to_owned).collect()
}

#[given(regex = r"^Stripe has an? (enabled|disabled) endpoint at (\S+) sending (.+)$")]
fn has_an_endpoint(world: &mut Weft, standing: String, url: String, sent: String) {
    stripe(world).make_endpoint(&filled(world, &url), standing == "enabled", &events(&sent));
}

#[given(regex = r"^Stripe has (\d+) enabled endpoints at (\S+)$")]
fn has_several(world: &mut Weft, how_many: usize, url: String) {
    for _ in 0..how_many {
        stripe(world).make_endpoint(&filled(world, &url), true, &events("all"));
    }
}

#[given("Stripe has no endpoint")]
fn has_none(world: &mut Weft) {
    let endpoints = weft_testkit::block_on(weft_ports::BillingEvents::endpoints(&*stripe(world)));
    assert_eq!(endpoints, Ok(Vec::new()));
}

#[given("Stripe lets the key read no endpoint")]
fn may_not_read(world: &mut Weft) {
    stripe(world).endpoint_key(EndpointKey::Neither);
}

#[given("Stripe does not answer for its endpoints")]
fn does_not_answer(world: &mut Weft) {
    stripe(world).endpoints_out_of_reach(true);
}

#[when("the control plane checks which events Stripe sends")]
async fn checks_the_endpoint(world: &mut Weft) {
    let state = world.control_plane.as_ref().expect("the control plane is not running");
    world.stripe_said = weft_control_plane::stripe_endpoint::pass(state).await;
}

#[then(expr = "its log says of Stripe {string}")]
fn its_log_says(world: &mut Weft, line: String) {
    assert_eq!(world.stripe_said, Some(filled(world, &line)));
}

#[then("Stripe was asked to change no endpoint")]
fn nothing_was_written(world: &mut Weft) {
    assert_eq!(stripe(world).events_asked_for(), Vec::new());
}
