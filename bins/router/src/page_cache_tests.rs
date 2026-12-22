use weft_testkit::TempDir;

use super::*;

fn answer(key: &str, body: &str) -> Answer {
    let headers = vec![("content-type".to_owned(), "text/html".to_owned())];
    Answer { key: key.to_owned(), status: 200, headers, rendered_ms: 5, body: body.as_bytes().to_vec() }
}

async fn keep(cache: &PageCache, dir: &Path, answer: &Answer) -> bool {
    let turn = cache.wait_turn(&file(dir, &answer.key)).await;
    cache.keep(&turn, answer).await
}

#[tokio::test]
async fn keeps_an_answer_and_reads_it_back_for_its_key_alone() {
    let (dir, cache) = (TempDir::new("page-cache"), PageCache::default());
    assert!(keep(&cache, dir.path(), &answer("blog?", "<h1>Hi\n</h1>")).await);
    let kept = file(dir.path(), "blog?");
    assert_eq!(PageCache::read(&kept, "blog?").await, Some(answer("blog?", "<h1>Hi\n</h1>")));
    assert_eq!(PageCache::read(&kept, "blog?page=2").await, None, "a file read for another key is no answer");
    assert_ne!(kept, file(dir.path(), "blog?page=2"));
}

#[tokio::test]
async fn never_answers_a_cookie_or_a_status_it_would_not_keep() {
    let dir = TempDir::new("page-cache");
    // As if brought back from the bucket, written by something other than this router.
    let line = r#"{"key":"blog?","status":200,"headers":[["Set-Cookie","session=someone"],["x-kept","1"]],"rendered_ms":1}"#;
    std::fs::write(file(dir.path(), "blog?"), format!("{line}\nbody")).unwrap();
    let read = PageCache::read(&file(dir.path(), "blog?"), "blog?").await.unwrap();
    assert_eq!(read.headers, [("x-kept".to_owned(), "1".to_owned())]);
    assert_eq!(read.body, b"body");
    let line = r#"{"key":"blog?","status":500,"headers":[],"rendered_ms":1}"#;
    std::fs::write(file(dir.path(), "blog?"), format!("{line}\nbroken")).unwrap();
    assert_eq!(PageCache::read(&file(dir.path(), "blog?"), "blog?").await, None);
}

#[tokio::test]
async fn gives_one_render_of_a_key_its_turn_at_a_time() {
    let (dir, cache) = (TempDir::new("page-cache"), PageCache::default());
    let (blog, data) = (file(dir.path(), "blog?"), file(dir.path(), "data?"));
    let turn = cache.try_turn(&blog).expect("a turn");
    assert!(cache.try_turn(&blog).is_none(), "a second render of the key waits");
    let other = cache.try_turn(&data).expect("another key renders at once");
    drop((turn, other));
    drop(cache.try_turn(&blog).expect("the turn is free again"));
    assert!(cache.turns.lock().unwrap().is_empty(), "nothing is left of turns nobody holds or waits for");
}

#[tokio::test]
async fn keeps_no_more_answers_than_its_revision_may() {
    let (dir, cache) = (TempDir::new("page-cache"), PageCache::default());
    assert!(keep(&cache, dir.path(), &answer("blog?", "one")).await);
    cache.tallies.lock().unwrap().get_mut(dir.path()).unwrap().answers = MOST_ANSWERS;
    assert!(
        keep(&cache, dir.path(), &answer("blog?", "two")).await,
        "an answer kept again takes no more room"
    );
    assert!(
        !keep(&cache, dir.path(), &answer("blog?page=2", "three")).await,
        "a new one is served, not kept"
    );
    assert!(!file(dir.path(), "blog?page=2").exists());
    assert!(cache.tallies.lock().unwrap()[dir.path()].said, "the router's log says so, once");
}

#[tokio::test]
async fn keeps_no_more_bytes_than_its_revision_may() {
    let (dir, cache) = (TempDir::new("page-cache"), PageCache::default());
    assert!(keep(&cache, dir.path(), &answer("blog?", "one")).await);
    cache.tallies.lock().unwrap().get_mut(dir.path()).unwrap().bytes = MOST_BYTES - 10;
    assert!(!keep(&cache, dir.path(), &answer("blog?page=2", &"a".repeat(64))).await);
    let large = answer("blog?page=3", &"a".repeat(LARGEST + 1));
    assert!(!keep(&PageCache::default(), dir.path(), &large).await, "nor an answer larger than the largest");
}

#[tokio::test]
async fn counts_the_answers_already_there_the_first_time() {
    let (dir, cache) = (TempDir::new("page-cache"), PageCache::default());
    for (name, body) in [("a", "12"), ("b", "345"), (".b.1.tmp", "half")] {
        std::fs::write(dir.path().join(name), body).unwrap();
    }
    cache.count(dir.path(), false).await;
    let tally = cache.tallies.lock().unwrap()[dir.path()];
    assert_eq!((tally.answers, tally.bytes), (2, 5), "what the agent brought back, not a write under way");
}

/// The agent removes a revision's answers once it is no longer routed and the disk is short: routed again, it is not
/// still full of them.
#[tokio::test]
async fn counts_afresh_a_revision_whose_answers_the_agent_removed() {
    let (data, cache) = (TempDir::new("page-cache"), PageCache::default());
    let dir = data.path().join("prj_1/rev_1");
    assert!(keep(&cache, &dir, &answer("blog?", "one")).await);
    cache.tallies.lock().unwrap().get_mut(&dir).unwrap().answers = MOST_ANSWERS;
    std::fs::remove_dir_all(&dir).unwrap();
    assert!(keep(&cache, &dir, &answer("blog?", "one")).await, "it keeps answers as before");
    assert_eq!(cache.tallies.lock().unwrap()[&dir].answers, 1);
}

#[tokio::test]
async fn marks_an_answer_stale_until_it_is_kept_again() {
    let (dir, cache) = (TempDir::new("page-cache"), PageCache::default());
    let blog = file(dir.path(), "blog?");
    cache.mark(&blog).await;
    assert!(!cache.marked(&blog), "no answer kept, nothing to mark");
    assert!(keep(&cache, dir.path(), &answer("blog?", "one")).await);
    cache.mark(&blog).await;
    assert!(cache.marked(&blog));
    assert!(keep(&cache, dir.path(), &answer("blog?", "two")).await);
    assert!(!cache.marked(&blog));
}

/// Hyper drops a render where it waits once its visitor has gone: room taken for a file that then could not be written
/// stayed taken, until the revision's cache was full of nothing.
#[test]
fn gives_back_the_room_of_an_answer_not_written_though_its_visitor_has_left() {
    let (dir, cache) = (TempDir::new("page-cache"), PageCache::default());
    let at = file(dir.path(), "blog?");
    std::fs::create_dir(&at).unwrap(); // no file can be put in its place
    let room = || {
        let tally = cache.tallies.lock().unwrap()[dir.path()];
        (tally.answers, tally.bytes)
    };
    // Whatever touches the disk waits its turn on one thread, held twice: until the look at what is there is asked for,
    // and from then until the visitor has left, so the write comes after.
    let runtime =
        tokio::runtime::Builder::new_current_thread().enable_time().max_blocking_threads(1).build().unwrap();
    let hold = || {
        let (go_on, waits) = std::sync::mpsc::channel::<()>();
        tokio::task::spawn_blocking(move || waits.recv());
        go_on
    };
    runtime.block_on(async {
        cache.count(dir.path(), false).await;
        let (before, turn, blog) = (room(), cache.wait_turn(&at).await, answer("blog?", "one"));
        let (mut look, mut write) = (Some(hold()), None);
        {
            let mut keeping = std::pin::pin!(cache.keep(&turn, &blog));
            let taken = std::future::poll_fn(|cx| {
                assert!(keeping.as_mut().poll(cx).is_pending(), "nothing is written yet");
                if let Some(look) = look.take() {
                    write = Some(hold());
                    drop(look);
                }
                if room() == before { std::task::Poll::Pending } else { std::task::Poll::Ready(()) }
            });
            taken.await;
        }
        drop(write);
        for _ in 0..1_000 {
            if room() == before {
                return;
            }
            tokio::time::sleep(std::time::Duration::from_millis(1)).await;
        }
        panic!("{:?} is still taken, where {before:?} was before", room());
    });
}
