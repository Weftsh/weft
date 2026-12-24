use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

use weft_contracts::{RouterLoad, Upstreams};
use weft_testkit::TempDir;

use super::{WITHIN, take};

const RECORD: &str = "run/prj_1.rev_2.web.pid";

/// A server that runs one process of prj_1, which the agent and the router both say is sent requests.
fn a_server() -> TempDir {
    let data = TempDir::new("features-turns");
    std::fs::create_dir(data.path().join("run")).unwrap();
    std::fs::write(data.path().join(RECORD), "1").unwrap();
    publish(&data, 3, &["127.0.0.1:3001"]);
    report(&data, 3, 0);
    data
}

fn publish(data: &TempDir, generation: u64, addresses: &[&str]) {
    let addresses = addresses.iter().map(|&address| address.to_owned()).collect();
    let upstreams = [("prj_1/rev_2".to_owned(), addresses)].into();
    let written = serde_json::to_vec(&Upstreams { upstreams, generation, ..Upstreams::default() }).unwrap();
    std::fs::write(data.path().join("upstreams.json"), written).unwrap();
}

fn report(data: &TempDir, generation: u64, in_flight: u32) {
    let in_flight = [("127.0.0.1:3001".to_owned(), in_flight)].into();
    let written = serde_json::to_vec(&RouterLoad { generation, in_flight, ..RouterLoad::default() }).unwrap();
    std::fs::write(data.path().join("load.json"), written).unwrap();
}

#[tokio::test(start_paused = true)]
async fn an_agent_on_a_slow_machine_is_given_the_turns_it_needs() {
    let (data, turns) = (a_server(), AtomicU32::new(0));
    // Out of the router, let go of, stopped: 18 s of turns where CI once gave 10.
    let turn = || async {
        tokio::time::sleep(Duration::from_secs(6)).await;
        if turns.fetch_add(1, Ordering::SeqCst) == 2 {
            std::fs::remove_file(data.path().join(RECORD)).unwrap();
        }
        "Ok(None)".to_owned()
    };
    assert_eq!(take(turn, data.path(), ("prj_1", 0), WITHIN).await, Ok(()));
    assert_eq!(turns.load(Ordering::SeqCst), 3, "and no more turns than that");
}

#[tokio::test(start_paused = true)]
async fn an_app_that_is_never_stopped_fails_the_step_which_says_what_the_agent_waits_for() {
    let data = a_server();
    // Taken from the router at 4, which never reads it; the turns after write the same again.
    let generation = AtomicU32::new(4);
    let turn = || async {
        publish(&data, u64::from(generation.fetch_add(1, Ordering::SeqCst)), &[]);
        report(&data, 3, 1);
        r#"Err(Unreachable("refused"))"#.to_owned()
    };
    let why = take(turn, data.path(), ("prj_1", 0), WITHIN).await.unwrap_err();
    for said in [
        r#"the server runs ["prj_1.rev_2.web.pid"] of prj_1, not 0"#,
        r#"the last turn: Err(Unreachable("refused")) after 0.0 s"#,
        "report generation 4, since which it sends prj_1 to []",
        r#"the router last reported generation 3, {"127.0.0.1:3001": 1} in flight"#,
    ] {
        assert!(why.contains(said), "{said} is not in: {why}");
    }
}

#[tokio::test(start_paused = true)]
async fn a_turn_that_never_ends_fails_the_step_too() {
    let data = a_server();
    let why = take(std::future::pending::<String>, data.path(), ("prj_1", 0), WITHIN).await.unwrap_err();
    assert!(why.contains("after 1 turns in 60.") && why.contains("still under way after 60.0 s"), "{why}");
}

#[tokio::test(start_paused = true)]
async fn another_projects_processes_are_not_counted() {
    let data = a_server();
    let none = || async { panic!("no turn was needed") };
    assert_eq!(take(none, data.path(), ("prj_1", 1), WITHIN).await, Ok(()));
    assert_eq!(take(none, data.path(), ("prj_10", 0), WITHIN).await, Ok(()));
}
