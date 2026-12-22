use weft_domain::CanonicalPath;
use weft_testkit::TempDir;

use super::super::{Answer, Key, PageCache};

fn blog(host: &str) -> Key {
    let (name, query, path) = ("blog".to_owned(), String::new(), CanonicalPath::of("/blog"));
    Key { name, query, path, host: host.to_owned(), given: format!("host: {host}\n") }
}

fn answer(key: &Key) -> Answer {
    Answer { key: key.to_string(), status: 200, headers: Vec::new(), rendered_ms: 1, body: b"page".to_vec() }
}

/// Two renders of one page at two hosts, the app asking for it at one while the other, which may have read what the app
/// has changed since, is on its way: whichever way they fall, no page older than what was asked for is kept.
#[tokio::test]
async fn a_render_on_its_way_at_another_host_as_the_app_asks_again_is_not_kept() {
    let (dir, cache) = (TempDir::new("page-cache"), PageCache::default());
    let (here, there) = (blog("a.example"), blog("b.example"));
    let (at_here, at_there) = (here.file(dir.path()), there.file(dir.path()));
    let before = cache.wait_turn(&at_there).await;
    let asked = cache.wait_turn(&at_here).await;
    assert!(cache.keep(&asked, &answer(&here)).await);
    cache.renewed_everywhere(&at_here).await;
    drop(asked);
    assert!(!cache.keep(&before, &answer(&there)).await, "read before the app asked");
    assert_eq!(PageCache::read(&at_there, &there).await, None);
    drop(before);
    let after = cache.wait_turn(&at_there).await;
    assert!(cache.keep(&after, &answer(&there)).await, "the next is as new as what was asked for");
    drop(after);
    assert!(PageCache::read(&at_here, &here).await.is_some(), "and the one asked for stays");
    assert!(cache.kept_elsewhere(&at_here).await);
}

#[tokio::test]
async fn what_expires_at_one_host_says_nothing_of_the_others() {
    let (dir, cache) = (TempDir::new("page-cache"), PageCache::default());
    let (here, there) = (blog("a.example"), blog("b.example"));
    let aside = Key { path: CanonicalPath::of("/blog/"), ..here.clone() };
    let files = [&here, &aside, &there].map(|key| key.file(dir.path()));
    for key in [&here, &aside, &there] {
        let turn = cache.wait_turn(&key.file(dir.path())).await;
        assert!(cache.keep(&turn, &answer(key)).await);
    }
    cache.mark_at_its_host(dir.path(), ("blog", ""), &files[0]).await;
    assert_eq!(files.each_ref().map(|file| cache.marked(file)), [false, true, false]);
    // One the app asked for goes at the others, and the room it had with it.
    cache.renewed_everywhere(&files[0]).await;
    assert_eq!(files.each_ref().map(|file| file.exists()), [true, true, false]);
    let tallies = cache.tallies.lock().unwrap();
    let held: u64 = files[..2].iter().map(|file| file.metadata().unwrap().len()).sum();
    assert_eq!((tallies[dir.path()].answers.len(), tallies[dir.path()].bytes), (2, held));
}

/// Hyper drops a render where it waits once its visitor has gone, and the write it asked for goes on without it: it is
/// still the page's one render until that has ended, and still not kept where the app has asked for the page since.
#[test]
fn a_page_the_app_asked_for_again_is_not_kept_though_its_visitor_left_as_it_was_written() {
    let (dir, cache) = (TempDir::new("page-cache"), PageCache::default());
    let (here, there) = (blog("a.example"), blog("b.example"));
    let (at_here, at_there) = (here.file(dir.path()), there.file(dir.path()));
    // Whatever touches the disk waits its turn on one thread, held from one look to the next until room is taken, so
    // the visitor leaves with the write still to come.
    let runtime = tokio::runtime::Builder::new_current_thread().max_blocking_threads(1).build().unwrap();
    let hold = || {
        let (go_on, waits) = std::sync::mpsc::channel::<()>();
        tokio::task::spawn_blocking(move || waits.recv());
        go_on
    };
    let taken = || cache.tallies.lock().unwrap()[dir.path()].answers.len();
    runtime.block_on(async {
        cache.count(dir.path(), false).await;
        let (turn, page) = (cache.wait_turn(&at_there).await, answer(&there));
        cache.renewed_everywhere(&at_here).await;
        let mut held = hold();
        {
            let mut keeping = std::pin::pin!(cache.keep(&turn, &page));
            let begun = std::future::poll_fn(|cx| {
                assert!(keeping.as_mut().poll(cx).is_pending(), "nothing is written yet");
                if taken() == 1 {
                    return std::task::Poll::Ready(());
                }
                held = hold(); // behind the look just asked for, which the one let go of had waiting
                std::task::Poll::Pending
            });
            begun.await;
        }
        drop(turn);
        assert!(cache.try_turn(&at_there).is_none(), "it is being written still");
        drop(held);
        // The disk's one thread is behind the write.
        tokio::task::spawn_blocking(|| ()).await.unwrap();
    });
    assert!(!at_there.exists(), "read before the app asked");
    let tallies = cache.tallies.lock().unwrap();
    assert_eq!((tallies[dir.path()].answers.len(), tallies[dir.path()].bytes), (0, 0));
    drop(tallies);
    assert!(cache.try_turn(&at_there).is_some());
}
