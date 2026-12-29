//! That each server has its own minute in the waits for a spread, by a clock of the test's own.

use std::time::Duration;

use serde_json::json;
use tokio::time::Instant;
use weft_contracts::HostRoute;
use weft_domain::SpreadPhase;

use super::{WITHIN, all_come, served_as, tables_name_each_other};

const HOME: &str = "srv_1";
const SPREAD: &str = "srv_2";

fn is_past(since: Instant, seconds: u64) -> bool {
    since.elapsed() >= Duration::from_secs(seconds)
}

/// `id`'s route for shop, naming the other server.
fn route(id: &str) -> HostRoute {
    let (other, from) = if id == HOME { (SPREAD, None) } else { (HOME, Some(HOME)) };
    let servers = json!([{ "id": other, "address": "127.0.0.1", "runs": ["r1"] }]);
    let route = json!({
        "host": "shop.test", "project": "prj_1", "revision": "r1", "environment": "production",
        "spread_from": from, "servers": servers
    });
    serde_json::from_value(route).unwrap()
}

#[tokio::test(start_paused = true)]
async fn tables_that_each_name_the_other_within_a_minute_are_waited_for_however_long_both_take() {
    let since = Instant::now();
    let table = async |id: &str| is_past(since, if id == SPREAD { 40 } else { 80 }).then(|| route(id));
    assert_eq!(tables_name_each_other(HOME, SPREAD, table).await, Ok(()));
    assert_eq!(since.elapsed().as_secs(), 80);
}

#[tokio::test(start_paused = true)]
async fn a_table_that_never_names_the_other_fails_the_step_a_minute_after_the_one_that_did() {
    let since = Instant::now();
    let table = async |id: &str| (id == SPREAD && is_past(since, 40)).then(|| route(id));
    let said = tables_name_each_other(HOME, SPREAD, table).await;
    assert_eq!(said, Err("srv_1's table never named srv_2 for shop".to_owned()));
    assert_eq!(since.elapsed().as_secs(), 40 + WITHIN.as_secs());
}

/// Waits for production on its home and two spreads: the first serves after 40 seconds and the second after 80, then each
/// server answers from its second of `answering` on, and `srv_4` has a process of it until `stops`.
async fn waits(since: Instant, answering: [u64; 3], stops: u64) -> Result<(), String> {
    let spreads = [SPREAD, "srv_3"];
    let look = async || {
        let serving = [(SPREAD, 40), ("srv_3", 80)].into_iter().filter(|(_, at)| is_past(since, *at));
        let running: Vec<_> = serving.map(|(id, _)| (id.to_owned(), SpreadPhase::Serving)).collect();
        let answers = async |id: &str| {
            let at = [HOME, SPREAD, "srv_3"].iter().position(|of| *of == id).unwrap();
            if is_past(since, answering[at]) { Ok(()) } else { Err(format!("{id} answers nothing")) }
        };
        let strays: &[&str] = if is_past(since, stops) { &[] } else { &["srv_4"] };
        served_as((HOME, &spreads), (HOME, &running), strays, answers).await
    };
    all_come(WITHIN, look).await
}

#[tokio::test(start_paused = true)]
async fn servers_that_each_serve_within_a_minute_are_waited_for_however_long_all_take() {
    let since = Instant::now();
    assert_eq!(waits(since, [120, 160, 200], 240).await, Ok(()));
    assert_eq!(since.elapsed().as_secs(), 240);
}

#[tokio::test(start_paused = true)]
async fn a_server_that_never_serves_fails_the_step_a_minute_after_the_last_that_did() {
    let since = Instant::now();
    assert_eq!(waits(since, [120, 160, u64::MAX], 0).await, Err("srv_3 answers nothing".to_owned()));
    assert_eq!(since.elapsed().as_secs(), 160 + WITHIN.as_secs());
}

#[tokio::test(start_paused = true)]
async fn production_placed_elsewhere_is_said_and_no_server_is_asked() {
    let nobody = async |id: &str| panic!("{id} was asked");
    let (_, said) = served_as((HOME, &[]), (SPREAD, &[]), &[], nobody).await.unwrap_err();
    assert_eq!(said, "shop's production is placed on srv_2");
}
