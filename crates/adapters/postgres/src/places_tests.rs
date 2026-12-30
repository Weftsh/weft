//! When a place is taken, and when it is free again.

use std::time::Duration;

use tokio::time::timeout;
use weft_domain::TeamId;
use weft_ports::EdgeStore as _;
use weft_testkit::time_that_ran::Limit;

use super::*;
use crate::connections::on_one_connection;
use crate::connections::tests::{all_idle, idle, who};
use crate::tests::run;

/// Whether `asks` waits still after a moment.
async fn waits_on(asks: impl Future) -> bool {
    // ast-grep-ignore: test-limit-counts-a-halt -- a moment in which nothing may come.
    timeout(Duration::from_millis(50), asks).await.is_err()
}

/// One place, to look at and to wait in.
fn one_place() -> (Arc<Semaphore>, Places) {
    let free = Arc::new(Semaphore::new(1));
    (Arc::clone(&free), Places::of(free))
}

#[test]
fn what_is_asked_in_a_row_has_one_connection_and_one_place_until_something_else_is_waited_for() {
    run(async {
        let stores = all_idle().await;
        let (all, (free, places)) = (idle(&stores), one_place());
        in_places(&places, async {
            let first = who(&stores).await;
            assert_eq!((who(&stores).await, free.available_permits(), idle(&stores)), (first, 0, all - 1));
            // Its place comes free, and not before its connection is back.
            let waited = without_a_place(async {
                let place = free.acquire().await.unwrap();
                assert_eq!(idle(&stores), all);
                drop(place);
                // Back as this ends: one that nobody waits for may still be on its way as the idle ones are counted.
                on_one_connection(who(&stores)).await;
                free.available_permits()
            });
            assert_eq!(waited.await, 1, "what is asked in there takes a place");
            who(&stores).await;
            assert_eq!(free.available_permits(), 0);
        })
        .await;
        drop(free.acquire().await.unwrap());
        assert_eq!(idle(&stores), all);
    });
}

/// Who has a transaction ends it without a word to `Connections`.
#[test]
fn a_transaction_keeps_its_place_until_something_else_is_asked_or_waited_for() {
    run(async {
        let stores = all_idle().await;
        let (free, places) = one_place();
        let begins = async || {
            let mut tx = stores.pool.begin().await.unwrap();
            assert_eq!(free.available_permits(), 0);
            sqlx::query("SELECT 1").execute(&mut *tx).await.unwrap();
            tx.commit().await.unwrap();
        };
        in_places(&places, async {
            who(&stores).await;
            begins().await;
            who(&stores).await;
            begins().await;
            without_a_place(async { assert_eq!(free.available_permits(), 1) }).await;
            begins().await;
        })
        .await;
        assert_eq!(free.available_permits(), 1);
    });
}

#[test]
fn a_statement_that_fails_leaves_its_place_and_the_next_has_one_again() {
    run(async {
        let stores = all_idle().await;
        let (free, places) = one_place();
        in_places(&places, async {
            sqlx::query("SELECT 1 / 0").execute(&stores.pool).await.unwrap_err();
            who(&stores).await;
        })
        .await;
        drop(free.acquire().await.unwrap());
    });
}

#[test]
fn what_waits_for_a_place_goes_on_without_one_once_they_are_closed() {
    run(async {
        let stores = all_idle().await;
        let (free, places) = one_place();
        let taken = free.acquire().await.unwrap();
        let (first, second) = (in_places(&places, who(&stores)), in_places(&places, who(&stores)));
        let mut both = std::pin::pin!(async { tokio::join!(first, second) });
        assert!(waits_on(both.as_mut()).await);
        places.close();
        Limit::of(Duration::from_secs(5)).wait_for(both).await.expect("one waits for a place still");
        drop(taken);
    });
}

/// Else whoever waits for that lock waits in the line for places too. Nor does it go on past the share afterwards.
#[test]
fn who_has_a_teams_lock_asks_without_a_place_until_the_lock_is_given_up() {
    run(async {
        let stores = all_idle().await;
        let (free, places) = one_place();
        let team = TeamId::parse("team_a").unwrap();
        in_places(&places, async {
            for given_back in [true, false] {
                who(&stores).await;
                let lock = stores.lock_edge(&team).await.unwrap();
                let taken = free.acquire().await.unwrap();
                let asks = async { (who(&stores).await, who(&stores).await) };
                let (first, second) =
                    Limit::of(Duration::from_secs(5)).wait_for(asks).await.expect("it is in line");
                assert_eq!(first, second, "what it asks in a row has one connection here too");
                match given_back {
                    true => stores.unlock_edge(lock).await,
                    false => drop(lock),
                }
                let mut next = std::pin::pin!(who(&stores));
                assert!(waits_on(next.as_mut()).await, "it has no place");
                drop(taken);
                next.await;
                assert_eq!(free.available_permits(), 0);
            }
        })
        .await;
        drop(free.acquire().await.unwrap());
    });
}

/// It has one to go before it, and not all that have not begun.
#[test]
fn what_is_begun_waits_behind_one_that_is_not_however_many_there_are() {
    run(async {
        let stores = all_idle().await;
        let (free, places) = one_place();
        let answered = std::sync::Mutex::new(Vec::new());
        let asks = async |name: &'static str| {
            who(&stores).await;
            answered.lock().unwrap().push(name);
            without_a_place(async {}).await;
        };
        let new = async |name| in_places(&places, asks(name)).await;
        let mut new = std::pin::pin!(async { tokio::join!(new("one"), new("two"), new("three")) });
        in_places(&places, async {
            who(&stores).await;
            // Nobody has the place until all of them wait for it, the one that is begun last.
            let taken = without_a_place(async { free.acquire().await.unwrap() }).await;
            assert!(waits_on(new.as_mut()).await);
            let mut begun = std::pin::pin!(asks("begun"));
            assert!(waits_on(begun.as_mut()).await);
            drop(taken);
            tokio::join!(begun, new);
        })
        .await;
        assert_eq!(*answered.lock().unwrap(), ["one", "begun", "two", "three"]);
    });
}

/// Or claims would wait behind every report that is sent, and reports behind every claim.
#[test]
fn a_new_one_waits_behind_one_new_one_of_another_kind_however_many_there_are() {
    run(async {
        let stores = all_idle().await;
        let (free, places) = one_place();
        let taken = free.acquire().await.unwrap();
        let answered = std::sync::Mutex::new(Vec::new());
        let asks = async |places: &Places, name: &'static str| {
            let one = async {
                who(&stores).await;
                // All six are one task, and the answer may be there at once. The others are polled before this one ends:
                // only then is the one that has its turn at the door by now in line, before this place is free again.
                tokio::task::yield_now().await;
                answered.lock().unwrap().push(name);
            };
            in_places(places, one).await;
        };
        let others = places.for_another_kind(Arc::new(Semaphore::new(0)));
        let all = async {
            let claims = async { tokio::join!(asks(&places, "a"), asks(&places, "b"), asks(&places, "c")) };
            let reports = async { tokio::join!(asks(&others, "1"), asks(&others, "2"), asks(&others, "3")) };
            tokio::join!(claims, reports)
        };
        let mut all = std::pin::pin!(all);
        assert!(waits_on(all.as_mut()).await);
        drop(taken);
        all.await;
        assert_eq!(*answered.lock().unwrap(), ["a", "1", "b", "2", "c", "3"]);
    });
}

/// It waits for whichever comes first, and those the place beside is for never wait for these.
#[test]
fn another_kind_takes_a_place_beside_these_and_gives_it_back() {
    run(async {
        let stores = all_idle().await;
        let ((free, places), beside) = (one_place(), Arc::new(Semaphore::new(1)));
        let others = places.for_another_kind(Arc::clone(&beside));
        let _taken = free.acquire().await.unwrap();
        in_places(&others, async {
            who(&stores).await;
            assert_eq!(beside.available_permits(), 0);
        })
        .await;
        let its = Limit::of(Duration::from_secs(5))
            .wait_for(beside.acquire())
            .await
            .expect("it is given back")
            .unwrap();
        let mut waits = std::pin::pin!(in_places(&others, who(&stores)));
        assert!(waits_on(waits.as_mut()).await);
        let mut claim = std::pin::pin!(in_places(&places, who(&stores)));
        assert!(waits_on(claim.as_mut()).await);
        drop(its);
        waits.await;
        assert!(waits_on(claim).await, "a claim has none but its own");
    });
}

/// Whoever notes the time once it has its place has waited by then, and asks at once.
#[test]
fn a_place_is_had_before_anything_is_asked_and_given_back_by_who_panics_with_it() {
    run(async {
        let stores = all_idle().await;
        let (free, places) = one_place();
        let taken = free.acquire().await.unwrap();
        let mut asks = std::pin::pin!(in_places(&places, async {
            have_a_place().await;
            assert_eq!(free.available_permits(), 0);
            let first = who(&stores).await;
            have_a_place().await;
            assert_eq!(who(&stores).await, first, "it had one");
        }));
        assert!(waits_on(asks.as_mut()).await, "it did not wait");
        drop(taken);
        Limit::of(Duration::from_secs(5)).wait_for(asks).await.expect("it waits for a second place");
        drop(free.acquire().await.unwrap());
        let shared = places.clone();
        let panics = tokio::spawn(async move {
            in_places(&shared, async {
                have_a_place().await;
                panic!("made up");
            })
            .await
        });
        assert!(panics.await.unwrap_err().is_panic());
        assert_eq!(free.available_permits(), 1);
        // In no share there is none to wait for.
        have_a_place().await;
    });
}

/// A loop's work: 32 teams' looks, each under its own team's lock, are else past the share together.
#[test]
fn who_has_a_teams_lock_is_in_line_where_the_places_are_for_that_too() {
    run(async {
        let stores = all_idle().await;
        let (free, places) = one_place();
        let team = TeamId::parse("team_a").unwrap();
        in_places(&places.under_locks_too(), async {
            who(&stores).await;
            let lock = stores.lock_edge(&team).await.unwrap();
            let taken = Limit::of(Duration::from_secs(5))
                .wait_for(free.acquire())
                .await
                .expect("held for a lock")
                .unwrap();
            let mut asks = std::pin::pin!(who(&stores));
            assert!(waits_on(asks.as_mut()).await, "it has no place");
            drop(taken);
            asks.await;
            stores.unlock_edge(lock).await;
        })
        .await;
    });
}
