use std::sync::Arc;
use std::time::Duration;

use tokio::time::Instant;
use weft_adapter_fakes::ManualClock;
use weft_ports::CertificateAuthority as _;
use weft_testkit::certificate_authority::ChallengeBoard;

use super::{WITHIN, comes_right, servers_serve_https};
use crate::world::Weft;

const HOST: &str = "shop.example.com";

/// A scenario whose servers serve HTTPS, and nothing else of it.
fn serving_https() -> Weft {
    let mut world = Weft::default();
    world.clock = Some(Arc::new(ManualClock::at(1_000)));
    servers_serve_https(&mut world);
    world
}

/// A router that asks the authority for `HOST`, `times` one after another.
fn a_router_orders(world: &Weft, times: usize) -> tokio::task::JoinHandle<()> {
    let authority = Arc::clone(world.authority.as_ref().unwrap());
    tokio::spawn(async move {
        for _ in 0..times {
            authority.issue(HOST, &ChallengeBoard::for_host(HOST)).await.unwrap();
        }
    })
}

/// What a step says that waits for `HOST` in `world`, looking for `each` at a time, and how long it waited.
async fn fails(world: Weft, each: Duration) -> (String, Duration) {
    let since = Instant::now();
    let waited = tokio::task::LocalSet::new();
    let step = waited.spawn_local(async move {
        let look = async || {
            tokio::time::sleep(each).await;
            Err::<(), _>("no certificate".to_owned())
        };
        comes_right(&world, Duration::from_millis(40), look).await;
    });
    waited.await;
    let failed = step.await.unwrap_err().into_panic();
    (failed.downcast_ref::<String>().unwrap().clone(), since.elapsed())
}

/// #1993: with a thousandth of a processor from this step on, a look and the pause after it took 20 to 50 seconds, and the order was not over
/// within the sixty the step gave all of its looks: "received fatal alert: AccessDenied".
#[tokio::test(start_paused = true)]
async fn an_order_that_goes_on_is_waited_for_however_long_each_look_takes() {
    let world = serving_https();
    let router = a_router_orders(&world, 1);
    let since = Instant::now();
    let look = async || {
        tokio::time::sleep(Duration::from_secs(35)).await;
        let issued = world.authority.as_ref().unwrap().issued();
        if issued.is_empty() { Err("no certificate".to_owned()) } else { Ok(()) }
    };
    comes_right(&world, Duration::from_millis(40), look).await;
    assert!(since.elapsed() > WITHIN, "the machine was not slow enough: {:?}", since.elapsed());
    router.await.unwrap();
}

#[tokio::test(start_paused = true)]
async fn a_certificate_nobody_orders_fails_the_step_after_the_same_minute() {
    let (said, waited) = fails(serving_https(), Duration::from_millis(10)).await;
    assert_eq!(said, "no certificate; for 60s nothing went on, with 0 order(s) under way");
    assert_eq!(waited.as_secs(), WITHIN.as_secs());
}

/// Each order goes on, and yet nothing comes of it.
#[tokio::test(start_paused = true)]
async fn a_router_that_orders_again_and_again_fails_the_step_too() {
    let world = serving_https();
    let router = a_router_orders(&world, usize::MAX);
    let failed =
        tokio::time::timeout(Duration::from_secs(600), fails(world, Duration::from_millis(10))).await;
    let (said, _) = failed.expect("the step waits for ever");
    assert!(said.starts_with("no certificate; for 60s nothing went on"), "{said}");
    router.abort();
}
