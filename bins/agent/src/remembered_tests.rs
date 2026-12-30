use std::sync::Barrier;
use std::sync::atomic::{AtomicU64, Ordering};

use weft_testkit::TempDir;

use super::{Keeper, Remembered, load};

/// What an agent of 0.1.32 wrote, which counted no stops by app.
#[test]
fn what_an_agent_from_before_over_memory_was_counted_kept_is_read_with_nothing_counted() {
    let data = TempDir::new("remembered-before");
    let written = r#"{"listening":{"prj_1.rev_1.web":["prj_1/rev_1",4001]},"sent":{"prj_1.rev_1.web":12},"replicas":{},
        "memory":{"prj_1.rev_1.web":[2,3]}}"#;
    std::fs::write(data.path().join("apps.json"), written).unwrap();
    let read = load(data.path()).unwrap();
    assert_eq!(read.listening.get("prj_1.rev_1.web"), Some(&("prj_1/rev_1".to_owned(), 4001)));
    assert_eq!(read.sent.get("prj_1.rev_1.web"), Some(&12));
    assert_eq!(read.memory.get("prj_1.rev_1.web"), Some(&(2, 3)));
    assert_eq!(read.over_memory, super::super::over_memory_kept::Kept::default());
}

#[test]
fn threads_remembering_at_once_each_keep_a_whole_file_and_the_newest_lands_last() {
    let data = TempDir::new("remembered");
    let keeper = Keeper::default();
    let taken = AtomicU64::new(0);
    let threads = 8;
    let start = Barrier::new(threads);
    let failures: Vec<String> = std::thread::scope(|scope| {
        let workers: Vec<_> = (0..threads)
            .map(|_| {
                scope.spawn(|| {
                    start.wait();
                    (0..200)
                        .filter_map(|_| {
                            // Each snapshot says how far it was taken, as the log shipper's offsets do.
                            let snapshot = || {
                                let at = taken.fetch_add(1, Ordering::SeqCst) + 1;
                                Remembered { sent: [("web".to_owned(), at)].into(), ..Remembered::default() }
                            };
                            let saved = keeper.save(data.path(), snapshot);
                            // A file another thread left torn reads as nothing.
                            let kept = load(data.path()).unwrap().sent.get("web").copied();
                            saved
                                .err()
                                .or_else(|| kept.is_none().then(|| "apps.json read as nothing".to_owned()))
                        })
                        .collect::<Vec<_>>()
                })
            })
            .collect();
        workers.into_iter().flat_map(|worker| worker.join().unwrap()).collect()
    });
    assert_eq!(failures, Vec::<String>::new(), "every save kept a whole file");
    let last = taken.load(Ordering::SeqCst);
    assert_eq!(
        load(data.path()).unwrap().sent.get("web"),
        Some(&last),
        "the newest snapshot is the one kept"
    );
}
