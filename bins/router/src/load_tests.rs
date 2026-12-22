use super::*;

fn addresses() -> Vec<String> {
    vec!["127.0.0.1:3001".to_owned(), "127.0.0.1:3002".to_owned()]
}

#[test]
fn sends_each_request_to_the_replica_with_the_fewest_in_flight() {
    let load = Arc::new(Load::default());
    let send = |addresses: &[String]| load.send(&load.matching("prj/rev"), addresses);
    let (first, a) = send(&addresses()).unwrap();
    let (second, b) = send(&addresses()).unwrap();
    assert_ne!(first, second, "the second request goes to the idle replica");
    drop(a);
    let (third, _c) = send(&addresses()).unwrap();
    assert_eq!(third, first, "the replica whose request finished is the idle one again");
    drop(b);
    assert!(send(&[]).is_none());
}

#[test]
fn takes_turns_between_replicas_with_nothing_in_flight() {
    let load = Arc::new(Load::default());
    let mut sent: Vec<String> = Vec::new();
    for _ in 0..4 {
        let (address, _done) = load.send(&load.matching("prj/rev"), &addresses()).unwrap();
        sent.push(address);
    }
    assert_eq!(sent, [addresses(), addresses()].concat(), "one after the other, not always the first");
}

#[test]
fn reports_an_app_as_routed_while_a_request_matched_to_it_is_not_yet_sent() {
    let load = Arc::new(Load::default());
    let table = BTreeSet::from(["prj/new".to_owned()]);
    let matched = load.matching("prj/old");
    assert!(load.report(1, 1_000, table.clone()).routed.contains("prj/old"), "it may still go there");
    let (_, at_replica) = load.send(&matched, &addresses()).unwrap();
    let report = load.report(2, 2_000, table.clone());
    assert!(!report.routed.contains("prj/old"), "sent: now it is counted in flight instead");
    assert_eq!(report.in_flight.values().sum::<u32>(), 1);
    drop((matched, at_replica));
    let unsent = load.matching("prj/old");
    drop(unsent);
    assert_eq!(load.report(3, 3_000, table).routed, BTreeSet::from(["prj/new".to_owned()]));
}

#[test]
fn reports_each_apps_busiest_moment_and_what_is_still_in_flight() {
    let load = Arc::new(Load::default());
    let send = || load.send(&load.matching("prj/rev"), &addresses());
    let held: Vec<_> = (0..3).filter_map(|_| send()).collect();
    let (_, last) = send().unwrap();
    drop(last);
    let report = load.report(7, 1_000, BTreeSet::new());
    assert_eq!((report.generation, report.peaks["prj/rev"]), (7, 4));
    assert_eq!(report.in_flight.values().sum::<u32>(), 3);
    drop(held);
    let next = load.report(8, 2_000, BTreeSet::new());
    assert_eq!(next.peaks.get("prj/rev"), Some(&4), "a spike is reported for ten seconds");
    assert!(next.in_flight.is_empty());
    for second in 0..9 {
        load.report(9 + second, 3_000, BTreeSet::new());
    }
    assert!(load.report(20, 13_000, BTreeSet::new()).peaks.is_empty(), "then a quiet app reports nothing");
}

#[test]
fn reports_how_each_apps_replicas_answered_and_the_busiest_one() {
    let load = Arc::new(Load::default());
    let send = || load.send(&load.matching("prj/rev"), &addresses()).unwrap().1;
    let three: Vec<InFlight> = (0..3).map(|_| send()).collect();
    three.iter().for_each(InFlight::answered);
    let report = load.report(1, 1_000, BTreeSet::new());
    let answers = report.answers["prj/rev"];
    assert_eq!((answers.answered, answers.busiest_replica), (3, 2), "two of three went to one replica");
    assert!(answers.median_us < 10_000_000, "timed from being sent to the replica: {answers:?}");
    drop(three);
    assert_eq!(load.report(2, 2_000, BTreeSet::new()).answers["prj/rev"].answered, 3, "for ten seconds");
    for second in 0..10 {
        load.report(3 + second, 3_000, BTreeSet::new());
    }
    assert!(load.report(20, 13_000, BTreeSet::new()).answers.is_empty(), "then nothing");
}

#[test]
fn a_replica_busy_since_an_earlier_report_counts_as_busy_when_it_answers() {
    let load = Arc::new(Load::default());
    let send = || load.send(&load.matching("prj/rev"), &addresses()).unwrap().1;
    let held: Vec<InFlight> = (0..4).map(|_| send()).collect();
    for second in 0..12 {
        load.report(1 + second, 1_000, BTreeSet::new());
    }
    held.iter().for_each(InFlight::answered);
    let report = load.report(20, 13_000, BTreeSet::new());
    assert_eq!(
        report.answers["prj/rev"].busiest_replica, 2,
        "two at each replica, still, though sent long ago"
    );
    drop(held);
    let later = load.report(21, 14_000, BTreeSet::new());
    assert_eq!(later.answers["prj/rev"].busiest_replica, 2, "the windows remember it");
    assert!(load.counts().app_at.is_empty(), "a replica with nothing in flight is forgotten");
}

#[test]
fn reaches_back_ten_seconds_however_often_it_reports() {
    let load = Arc::new(Load::default());
    load.send(&load.matching("prj/rev"), &addresses()).unwrap().1.answered();
    for tenth in 1..=100 {
        assert_eq!(
            load.report(tenth, 1_000 + tenth * 100, BTreeSet::new()).answers["prj/rev"].answered,
            1,
            "still there {tenth} tenths of a second later"
        );
    }
    let gone = load.report(101, 11_100, BTreeSet::new());
    assert!(gone.answers.is_empty(), "gone ten seconds after the report that first carried it");
    for _ in 0..=MOST_WINDOWS {
        load.report(102, 11_100, BTreeSet::new());
    }
    assert_eq!(load.counts().recent.len(), MOST_WINDOWS, "and never more windows than that");
}

/// The router writes its report every second, and a test or a second router task may write it at the same
/// moment: no write may find its own file taken from under it.
#[test]
fn writes_the_report_from_several_threads_at_once() {
    let dir = weft_testkit::TempDir::new("load-write");
    let report = Load::default().report(1, 1_000, BTreeSet::new());
    std::thread::scope(|scope| {
        let writers: Vec<_> = (0..8)
            .map(|_| scope.spawn(|| (0..200).map(|_| write(dir.path(), &report)).collect::<Vec<_>>()))
            .collect();
        for writer in writers {
            for written in writer.join().unwrap() {
                written.unwrap();
            }
        }
    });
    assert!(dir.path().join("load.json").exists());
}
