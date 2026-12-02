//! Runs every scenario in `specs/features` that is not tagged `@pending`. A step with no definition fails
//! the run, so a scenario cannot pass by being skipped.
//!
//! `cargo run -p weft-features` (the `features` gate in `cargo xtask`).
// This crate is test code: a broken promise must fail loudly, like a failing assertion. Cucumber hands each
// step its captures as owned Strings, so `needless_pass_by_value` cannot apply to step functions.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::needless_pass_by_value
)]

mod steps;
mod world;

use cucumber::World as _;

use crate::world::Weft;

#[tokio::main]
async fn main() {
    let features = concat!(env!("CARGO_MANIFEST_DIR"), "/../../specs/features");
    Weft::cucumber()
        .fail_on_skipped()
        .filter_run_and_exit(features, |feature, _rule, scenario| {
            !feature.tags.iter().chain(&scenario.tags).any(|tag| tag == "pending")
        })
        .await;
}
