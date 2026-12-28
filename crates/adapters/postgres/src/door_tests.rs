//! Who has the turn next.

use std::sync::atomic::{AtomicBool, Ordering};

use tokio::task::{JoinHandle, yield_now};

use super::*;

type Went = Arc<Mutex<Vec<&'static str>>>;

/// One that comes to `door`, and says so in `went` once it has had its turn. It waits there as this ends.
async fn comes(
    door: &Door,
    went: &Went,
    name: &'static str,
    news: Option<&Arc<AtomicBool>>,
) -> JoinHandle<()> {
    let (door, went, news) = (door.clone(), Arc::clone(went), news.cloned());
    let one = tokio::spawn(async move {
        let news = news.map(|news| Box::new(move || news.load(Ordering::SeqCst)) as News);
        let _turn = door.turn(news).await;
        went.lock().unwrap().push(name);
    });
    yield_now().await;
    one
}

async fn all_gone(all: Vec<JoinHandle<()>>) {
    for one in all {
        one.await.unwrap();
    }
}

#[tokio::test]
async fn one_whose_news_came_while_it_waited_goes_past_the_others_and_then_the_first_goes() {
    let (door, went, news) = (Door::default(), Went::default(), Arc::new(AtomicBool::new(false)));
    let turn = door.turn(None).await;
    let mut all = Vec::new();
    for (name, news) in [
        ("b1", None),
        ("b2", None),
        ("a1", Some(&news)),
        ("a2", Some(&news)),
        ("b3", None),
        ("a3", Some(&news)),
    ] {
        all.push(comes(&door, &went, name, news).await);
    }
    news.store(true, Ordering::SeqCst);
    drop(turn);
    all_gone(all).await;
    assert_eq!(*went.lock().unwrap(), ["a1", "b1", "a2", "b2", "a3", "b3"]);
}

#[tokio::test]
async fn with_no_news_they_go_in_the_order_they_came() {
    let (door, went, none) = (Door::default(), Went::default(), Arc::new(AtomicBool::new(false)));
    let turn = door.turn(None).await;
    let mut all = Vec::new();
    for (name, news) in [("one", None), ("two", Some(&none)), ("three", None)] {
        all.push(comes(&door, &went, name, news).await);
    }
    drop(turn);
    all_gone(all).await;
    assert_eq!(*went.lock().unwrap(), ["one", "two", "three"]);
}

/// An agent hung up as it waited, or with the turn on its way to it.
#[tokio::test]
async fn the_turn_of_one_that_was_given_up_goes_to_the_next() {
    let (door, went) = (Door::default(), Went::default());
    let turn = door.turn(None).await;
    let hung_up = comes(&door, &went, "hung up", None).await;
    let mut given = Box::pin(door.turn(None));
    tokio::select! {
        biased;
        _ = given.as_mut() => panic!("it is another's"),
        () = async {} => {}
    }
    let last = comes(&door, &went, "last", None).await;
    hung_up.abort();
    assert!(hung_up.await.unwrap_err().is_cancelled());
    drop(turn);
    // It is given to this one, which never looks.
    drop(given);
    last.await.unwrap();
    assert_eq!(*went.lock().unwrap(), ["last"]);
    assert!(door.turn(None).await.is_some(), "nobody has it, and it is not free");
}

#[tokio::test]
async fn a_door_that_closes_lets_all_go_on() {
    let (door, went) = (Door::default(), Went::default());
    let _turn = door.turn(None).await;
    let waits = comes(&door, &went, "waits", None).await;
    door.close();
    waits.await.unwrap();
    assert!(door.turn(None).await.is_none());
}
