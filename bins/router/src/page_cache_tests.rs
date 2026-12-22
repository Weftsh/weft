use serde_json::json;
use weft_domain::{ConfigKind, DeploySpec};
use weft_testkit::TempDir;

use super::*;
use crate::state::RouterState;

/// The key of `asked`, a function and its query key, at the path `/blog`.
fn key(asked: &str) -> Key {
    at(asked, "/blog")
}

fn at(asked: &str, path: &str) -> Key {
    let (name, query) = asked.split_once('?').unwrap();
    Key { name: name.to_owned(), query: query.to_owned(), path: CanonicalPath::of(path) }
}

fn answer(key: &Key, body: &str) -> Answer {
    let headers = vec![("content-type".to_owned(), "text/html".to_owned())];
    Answer { key: key.to_string(), status: 200, headers, rendered_ms: 5, body: body.as_bytes().to_vec() }
}

async fn keep(cache: &PageCache, dir: &Path, key: &Key, body: &str) -> bool {
    let turn = cache.wait_turn(&key.file(dir)).await;
    cache.keep(&turn, &answer(key, body)).await
}

#[tokio::test]
async fn keeps_an_answer_and_reads_it_back_for_its_key_alone() {
    let (dir, cache) = (TempDir::new("page-cache"), PageCache::default());
    let blog = key("blog?");
    assert!(keep(&cache, dir.path(), &blog, "<h1>Hi\n</h1>").await);
    let kept = blog.file(dir.path());
    assert_eq!(PageCache::read(&kept, &blog).await, Some(answer(&blog, "<h1>Hi\n</h1>")));
    for other in [key("blog?page=2"), key("data?"), at("blog?", "/blog/")] {
        assert_eq!(PageCache::read(&kept, &other).await, None, "a file read for another key is no answer");
        assert_ne!(kept, other.file(dir.path()));
    }
}

#[tokio::test]
async fn never_answers_a_cookie_or_a_status_it_would_not_keep() {
    let dir = TempDir::new("page-cache");
    // As if brought back from the bucket, written by something other than this router.
    let (blog, kept) = (key("blog?"), key("blog?").file(dir.path()));
    let line = r#"{"key":"/blog blog?","status":200,"headers":[["Set-Cookie","session=someone"],["x-kept","1"]],"rendered_ms":1}"#;
    std::fs::write(&kept, format!("{line}\nbody")).unwrap();
    let read = PageCache::read(&kept, &blog).await.unwrap();
    assert_eq!(read.headers, [("x-kept".to_owned(), "1".to_owned())]);
    assert_eq!(read.body, b"body");
    let line = r#"{"key":"/blog blog?","status":500,"headers":[],"rendered_ms":1}"#;
    std::fs::write(&kept, format!("{line}\nbroken")).unwrap();
    assert_eq!(PageCache::read(&kept, &blog).await, None);
}

#[tokio::test]
async fn gives_one_render_of_a_key_its_turn_at_a_time() {
    let (dir, cache) = (TempDir::new("page-cache"), PageCache::default());
    let (blog, data) = (key("blog?").file(dir.path()), key("data?").file(dir.path()));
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
    assert!(keep(&cache, dir.path(), &key("blog?"), "one").await);
    let others = (1..MOST_ANSWERS).map(|n| format!("{n}-{n}"));
    cache.tallies.lock().unwrap().get_mut(dir.path()).unwrap().answers.extend(others);
    assert!(keep(&cache, dir.path(), &key("blog?"), "two").await, "an answer kept again takes no more room");
    assert!(!keep(&cache, dir.path(), &key("blog?page=2"), "three").await, "a new one is served, not kept");
    assert!(!key("blog?page=2").file(dir.path()).exists());
    assert!(cache.tallies.lock().unwrap()[dir.path()].said, "the router's log says so, once");
}

#[tokio::test]
async fn keeps_no_more_bytes_than_its_revision_may() {
    let (dir, cache) = (TempDir::new("page-cache"), PageCache::default());
    assert!(keep(&cache, dir.path(), &key("blog?"), "one").await);
    cache.tallies.lock().unwrap().get_mut(dir.path()).unwrap().bytes = MOST_BYTES - 10;
    assert!(!keep(&cache, dir.path(), &key("blog?page=2"), &"a".repeat(64)).await);
    let large = "a".repeat(LARGEST + 1);
    assert!(
        !keep(&PageCache::default(), dir.path(), &key("blog?page=3"), &large).await,
        "nor an answer larger than the largest"
    );
}

#[tokio::test]
async fn counts_the_answers_already_there_the_first_time() {
    let (dir, cache) = (TempDir::new("page-cache"), PageCache::default());
    for (name, body) in [("a-1", "12"), ("b-2", "345"), (".b.1.tmp", "half"), ("0a1b", "an older release's")]
    {
        std::fs::write(dir.path().join(name), body).unwrap();
    }
    cache.count(dir.path()).await;
    let tally = cache.tallies.lock().unwrap()[dir.path()].clone();
    assert_eq!(
        (tally.answers.len(), tally.bytes),
        (2, 5),
        "what the agent brought back, not a write under way"
    );
    assert!(!dir.path().join("0a1b").exists(), "what no key finds again gives its room back");
}

#[tokio::test]
async fn marks_an_answer_stale_until_it_is_kept_again() {
    let (dir, cache) = (TempDir::new("page-cache"), PageCache::default());
    let (blog, nothing) = (key("blog?"), Path::new(""));
    let file = blog.file(dir.path());
    cache.mark(dir.path(), ("blog", ""), nothing).await;
    assert!(!cache.marked(&file), "no answer kept, nothing to mark");
    assert!(keep(&cache, dir.path(), &blog, "one").await);
    cache.mark(dir.path(), ("blog", ""), nothing).await;
    assert!(cache.marked(&file));
    assert!(keep(&cache, dir.path(), &blog, "two").await);
    assert!(!cache.marked(&file));
}

#[tokio::test]
async fn marks_a_page_at_every_path_it_is_kept_at_and_no_other_page() {
    let (dir, cache) = (TempDir::new("page-cache"), PageCache::default());
    let keys = [
        at("blog?", "/blog"),
        at("blog?", "/blog/"),
        at("blog?", "/news"),
        at("blog?page=2", "/blog"),
        at("data?", "/blog"),
    ];
    for key in &keys {
        assert!(keep(&cache, dir.path(), key, "one").await);
    }
    cache.mark(dir.path(), ("blog", ""), &keys[0].file(dir.path())).await;
    let marked = keys.map(|key| cache.marked(&key.file(dir.path())));
    assert_eq!(marked, [false, true, true, false, false], "all of its own but the one just rendered");
}

/// The folder of `revision`, once the newest table names it alone and a request for it has had its routes read.
fn pushed(data: &Path, state: &RouterState, revision: &str) -> PathBuf {
    let spec = serde_json::to_vec(&DeploySpec::empty(ConfigKind::Vercel)).unwrap();
    crate::whole::write(&data.join(format!("builds/shop/{revision}.deploy.json")), &spec).unwrap();
    let route =
        json!({ "host": "shop.test", "project": "shop", "revision": revision, "environment": "production" });
    let table = json!({ "routes": [route] }).to_string();
    crate::whole::write(&data.join("routes.json"), table.as_bytes()).unwrap();
    let table = state.routes.current(&data.join("routes.json"));
    state.compiled(table.every_route().next().unwrap()).unwrap();
    data.join("page-cache/shop").join(revision)
}

/// Every push is a revision: the name of each answer each one ever kept stayed in memory until the router stopped.
#[tokio::test]
async fn remembers_the_answers_of_no_revision_the_table_has_stopped_naming() {
    let dir = TempDir::new("page-cache-pushes");
    let (state, blog, data) = (RouterState::new(dir.path()), key("blog?"), key("data?"));
    for n in 1..=20 {
        let folder = pushed(dir.path(), &state, &format!("rev_{n}"));
        assert!(
            keep(&state.pages, &folder, &blog, "one").await
                && keep(&state.pages, &folder, &data, "one").await
        );
        state.pages.mark(&folder, ("blog", ""), Path::new("")).await;
    }
    let (tallies, marked) =
        (state.pages.tallies.lock().unwrap().len(), state.pages.marked.lock().unwrap().len());
    assert_eq!((tallies, marked), (1, 1), "of twenty pushes, only the newest");
    let back = pushed(dir.path(), &state, "rev_1");
    assert!(PageCache::read(&data.file(&back), &data).await.is_some(), "rolled back, it finds what it kept");
    assert_eq!(
        PageCache::read(&blog.file(&back), &blog).await,
        None,
        "but nothing stale, which no mark says now"
    );
    state.pages.count(&back).await;
    assert_eq!(state.pages.tallies.lock().unwrap()[&back].answers.len(), 1, "and counts it from the disk");
}

/// A revision may be let go of while an answer of it is on its way to the disk: counted as empty, it would keep twice
/// what it may and a mark would miss all it had kept, were it ever routed again.
#[tokio::test]
async fn an_answer_under_way_as_its_revision_is_let_go_of_leaves_no_count_behind() {
    let (dir, cache) = (TempDir::new("page-cache"), PageCache::default());
    cache.count(dir.path()).await;
    assert!(cache.take(dir.path(), "a-1", None, 5));
    cache.tallies.lock().unwrap().clear();
    cache.give_back(dir.path(), "a-1", None, 5);
    assert!(!cache.take(dir.path(), "b-2", None, 5), "served, and not kept");
    assert!(cache.tallies.lock().unwrap().is_empty());
}
