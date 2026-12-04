use std::sync::Barrier;
use std::sync::atomic::{AtomicU64, Ordering};

use weft_testkit::TempDir;

use super::{Keeper, Remembered, load};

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
                            let kept = load(data.path()).sent.get("web").copied();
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
    assert_eq!(load(data.path()).sent.get("web"), Some(&last), "the newest snapshot is the one kept");
}
