use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::time::Duration;

use super::super::server_data::ServerData;
use super::Late;

/// A loop that, told to stop, finishes its pass `late` later and keeps the agent's apps.json as the agent does,
/// making the folder again if it has gone; it says so on `wrote`.
fn slow_agent(
    folder: &std::path::Path,
    late: Duration,
) -> (Arc<AtomicBool>, std::thread::JoinHandle<()>, mpsc::Receiver<()>) {
    let (stop, told) = (Arc::new(AtomicBool::new(false)), Arc::new(AtomicBool::new(false)));
    let told_here = Arc::clone(&told);
    let stop_here = Arc::clone(&stop);
    let (wrote, written) = mpsc::channel();
    let folder = folder.to_owned();
    let thread = std::thread::spawn(move || {
        told_here.store(true, Ordering::SeqCst);
        while !stop_here.load(Ordering::SeqCst) {
            std::thread::sleep(Duration::from_millis(1));
        }
        std::thread::sleep(late);
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("apps.json"), r#"{"listening":{},"sent":{},"replicas":{}}"#).unwrap();
        wrote.send(()).unwrap();
    });
    while !told.load(Ordering::SeqCst) {
        std::thread::sleep(Duration::from_millis(1));
    }
    (stop, thread, written)
}

#[test]
fn the_folder_of_an_agent_that_outlives_its_scenario_goes_once_it_has_stopped() {
    let late = Late::new();
    let data = ServerData::new("weft-features-late");
    let folder = data.path().to_owned();
    let (stop, thread, written) = slow_agent(&folder, Duration::from_millis(300));
    stop.store(true, Ordering::SeqCst);
    late.wait(thread, &folder, data.writes(), Duration::from_millis(20));
    drop(data);
    assert_eq!(late.ended(Duration::from_secs(10)), Vec::<std::path::PathBuf>::new());
    written.recv_timeout(Duration::from_secs(10)).expect("the agent never kept apps.json");
    assert!(
        !folder.exists(),
        "the agent made its folder again after its scenario removed it: {}",
        folder.display()
    );
}

#[test]
fn the_folder_of_an_agent_stopped_late_stays_while_its_server_is_there() {
    let late = Late::new();
    let data = ServerData::new("weft-features-late");
    let folder = data.path().to_owned();
    let (stop, thread, written) = slow_agent(&folder, Duration::from_millis(300));
    stop.store(true, Ordering::SeqCst);
    late.wait(thread, &folder, data.writes(), Duration::from_millis(20));
    assert_eq!(late.ended(Duration::from_secs(10)), Vec::<std::path::PathBuf>::new());
    written.recv_timeout(Duration::from_secs(10)).expect("the agent never kept apps.json");
    assert!(folder.join("apps.json").exists(), "a server cut off mid-scenario lost its folder");
    drop(data);
    assert!(!folder.exists());
}

#[test]
fn an_agent_that_stops_in_time_is_not_waited_for_again() {
    let late = Late::new();
    let data = ServerData::new("weft-features-late");
    let folder = data.path().to_owned();
    let (stop, thread, written) = slow_agent(&folder, Duration::ZERO);
    stop.store(true, Ordering::SeqCst);
    late.wait(thread, &folder, data.writes(), Duration::from_secs(10));
    written.try_recv().expect("the wait ended before the agent did");
    assert_eq!(late.ended(Duration::ZERO), Vec::<std::path::PathBuf>::new());
}

#[test]
fn an_agent_that_never_stops_is_named() {
    let late = Late::new();
    let data = ServerData::new("weft-features-late");
    let folder = data.path().to_owned();
    let (stop, thread, _written) = slow_agent(&folder, Duration::ZERO);
    late.wait(thread, &folder, data.writes(), Duration::from_millis(20));
    drop(data);
    assert_eq!(late.ended(Duration::from_millis(100)), vec![folder]);
    stop.store(true, Ordering::SeqCst);
    assert_eq!(late.ended(Duration::from_secs(10)), Vec::<std::path::PathBuf>::new());
}
