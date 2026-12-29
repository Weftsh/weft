//! That each server has its own minute in the waits for a spread, by a clock of the test's own, and that a step goes on
//! only once the control plane is done with the word it waited for.

use std::pin::pin;
use std::task::Poll;
use std::time::Duration;

use serde_json::json;
use tokio::time::Instant;
use weft_contracts::HostRoute;
use weft_domain::{ProjectId, SpreadPhase, TeamId, Timestamp};
use weft_ports::{AppStateStore as _, SpreadStore as _};

use super::{
    SHOP, TOKEN, WITHIN, Weft, all_come, says_it_runs, served_as, shop, spread_to, tables_name_each_other,
};
use crate::steps::autoscaling_load::{calls_in, deployed_on};
use crate::steps::placement::agent_call;
use crate::steps::projects::{start_control_plane, weft};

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

/// shop's production on `HOME`, which has said that it has the app's certificate, and starting on `SPREAD`: both played
/// through the agent API, so that nothing is said but what a test says.
async fn played() -> (Weft, ProjectId, String) {
    let mut world = Weft::default();
    start_control_plane(&mut world, false, false).await;
    let made = weft(&world, "weft projects create shop --repo acme/shop", TOKEN).await;
    assert_eq!(made.code, 0, "{made:?}");
    calls_in(&mut world, HOME, 2048, 2).await;
    deployed_on(&mut world, "weft deploy shop", "shop", HOME, Some(&"c".repeat(40))).await;
    calls_in(&mut world, SPREAD, 2048, 2).await;
    let project = shop(&world).await;
    let state = world.control_plane.as_ref().unwrap();
    let revision = state.deployments().list(&project).await.unwrap().revisions[0].id.to_string();
    let host = crate::steps::hosts::scoped_host(&world, SHOP).await;
    let has = json!([{ "host": host, "state": "active", "not_after": 9_999_999_999_999_u64 }]);
    says_shop_runs(&world, HOME, (&project, &revision), has).await;
    spread_to(&world, SPREAD).await;
    (world, project, revision)
}

/// `id`'s agent says that shop's `revision` runs there, and `tls` of its certificates.
async fn says_shop_runs(
    world: &Weft,
    id: &str,
    (project, revision): (&ProjectId, &str),
    tls: serde_json::Value,
) {
    let apps = json!([{ "project": project.as_str(), "revision": revision, "state": "running" }]);
    let report = json!({ "server": id, "apps": apps, "tls": tls, "answers_sent_on_challenges": true });
    agent_call(world, "POST", weft_contracts::APPS_ROUTE.1.to_owned(), Some(report)).await;
}

/// #2007: the control plane keeps a server's word first, and judges its spread by the clock after. A step that went on
/// between the two had its minute pass there: the home was quiet by then, and the spread served without the certificate.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_minute_after_a_spread_says_that_it_runs_never_passes_while_its_word_is_judged() {
    let (world, project, revision) = played().await;
    let state = world.control_plane.as_ref().unwrap();
    let (keeps, kept) = tokio::sync::oneshot::channel();
    let (lets_go, let_go) = std::sync::mpsc::channel::<()>();
    // The spreads that start on its server are read first of all, once the word is kept.
    state.servers.after_the_next_read(move |_| {
        keeps.send(()).unwrap();
        let _ = let_go.recv();
    });
    let step = async {
        kept.await.unwrap();
        // ast-grep-ignore: stored-word-read-as-answered -- that it is stored, and not answered yet, is what is held here.
        let words = state.app_states.read(&TeamId::first(), Timestamp::from_millis(0)).await.unwrap();
        assert!(words.iter().any(|word| word.server.as_str() == SPREAD), "held before the word was kept");
        let minute = || world.clock.as_ref().unwrap().advance(Duration::from_secs(60));
        let mut waits = pin!(says_it_runs(&world, SPREAD, &project));
        let looked = std::future::poll_fn(|cx| Poll::Ready(waits.as_mut().poll(cx))).await;
        if looked.is_ready() {
            minute();
        }
        lets_go.send(()).unwrap();
        if looked.is_pending() {
            waits.await.unwrap();
            minute();
        }
    };
    tokio::join!(says_shop_runs(&world, SPREAD, (&project, &revision), json!([])), step);
    let spreads = state.servers.spreads_of(&[project]).await.unwrap();
    assert_eq!(spreads[0].phase, SpreadPhase::Starting, "it serves without the certificate its home has");
}

#[tokio::test(start_paused = true)]
async fn a_word_that_is_never_answered_fails_the_step_after_a_minute_and_names_the_server() {
    let (world, project, revision) = played().await;
    says_shop_runs(&world, SPREAD, (&project, &revision), json!([])).await;
    assert_eq!(says_it_runs(&world, SPREAD, &project).await, Ok(()));
    let _never_answered = world.serving.as_ref().unwrap().words().begins(SPREAD);
    let since = Instant::now();
    let why = "the control plane never answered a word of srv_2's that it runs shop";
    assert_eq!(says_it_runs(&world, SPREAD, &project).await, Err(why.to_owned()));
    assert_eq!(since.elapsed().as_secs(), WITHIN.as_secs());
}
