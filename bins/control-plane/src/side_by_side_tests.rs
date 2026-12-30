use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use tokio::sync::Barrier;
use weft_testkit::time_that_ran::Limit;

use super::*;

#[tokio::test]
async fn does_everything_in_order_with_no_more_together_than_its_most() {
    let (now, most) = (Arc::new(AtomicUsize::new(0)), Arc::new(AtomicUsize::new(0)));
    let work = (0..50_usize).map(|n| {
        let (now, most) = (Arc::clone(&now), Arc::clone(&most));
        async move {
            most.fetch_max(now.fetch_add(1, Ordering::SeqCst) + 1, Ordering::SeqCst);
            for _ in n..100 {
                tokio::task::yield_now().await;
            }
            now.fetch_sub(1, Ordering::SeqCst);
            n
        }
    });
    let done = side_by_side(&[Arc::new(Semaphore::new(8))], work).await;
    assert_eq!(done, (0..50).map(Some).collect::<Vec<_>>());
    assert_eq!(most.load(Ordering::SeqCst), 8);
}

/// Each look waits until all of them are under way, so one team at a time would never end.
#[tokio::test]
async fn a_team_whose_look_is_slow_or_fails_holds_up_no_other_teams() {
    let teams: Vec<TeamId> = (0..20).map(|n| TeamId::parse(&format!("team_{n}")).unwrap()).collect();
    let all_waiting = Arc::new(Barrier::new(teams.len()));
    let looks = each_team(teams.clone(), |team| {
        let all_waiting = Arc::clone(&all_waiting);
        async move {
            all_waiting.wait().await;
            assert_ne!(team.as_str(), "team_1");
            if team.as_str() == "team_2" { Err("refused".to_owned()) } else { Ok(team) }
        }
    });
    let looked = Limit::of(Duration::from_secs(10)).wait_for(looks).await.expect("one at a time");
    assert_eq!(looked.iter().filter(|(team, said)| said.as_ref() == Ok(team)).count(), 18);
    assert_eq!(looked[1].1, Err("its look panicked".to_owned()));
    assert_eq!(looked[2].1, Err("refused".to_owned()));
    assert_eq!(looked.into_iter().map(|(team, _)| team).collect::<Vec<_>>(), teams);
}

#[tokio::test]
async fn one_that_panics_gives_its_turn_back() {
    let work = (0..3).map(|n| async move {
        assert!(n != 0, "the first of them");
        n
    });
    assert_eq!(side_by_side(&[Arc::new(Semaphore::new(1))], work).await, [None, Some(1), Some(2)]);
}

#[tokio::test]
async fn looks_end_each_in_their_own_time_and_a_team_has_one_at_once() {
    let [slow, panics, quick] = ["team_1", "team_2", "team_3"].map(|id| TeamId::parse(id).unwrap());
    let mut looks = LooksUnderWay::at_most(2);
    assert_eq!(looks.next().await, None);
    looks.begin(slow.clone(), std::future::pending());
    looks.begin(slow.clone(), async { Ok(1) });
    looks.begin(panics.clone(), async { panic!("this one") });
    assert_eq!(looks.next().await, Some((panics.clone(), Err("its look panicked".to_owned()))));
    assert!(looks.has(&slow) && !looks.has(&panics));
    looks.begin(quick.clone(), async { Ok(3) });
    assert_eq!(looks.next().await, Some((quick, Ok(3))), "in the turn of the one that panicked");
    looks.begin(panics.clone(), std::future::pending());
    looks.begin(TeamId::parse("team_4").unwrap(), async { Ok(4) });
    // ast-grep-ignore: test-limit-counts-a-halt (a real time, in which none may end)
    let waited = tokio::time::timeout(Duration::from_millis(50), looks.next()).await;
    assert!(waited.is_err(), "both turns are taken: {waited:?}");
    assert!(looks.has(&panics) && looks.has(&TeamId::parse("team_4").unwrap()));
}

/// The first piece has the one turn for as long as the list may still begin, and each says whether it began in time.
#[tokio::test(start_paused = true)]
async fn what_waits_too_long_for_its_turn_is_told_so_and_what_came_before_the_list_does_not_count() {
    let (limit, one_turn) = (Duration::from_secs(20), Arc::new(Semaphore::new(1)));
    let told = |takes: Vec<u64>| {
        begun_within(limit, takes, |takes, begins| {
            let work = async move {
                let in_time = begins.in_time();
                tokio::time::sleep(Duration::from_secs(takes)).await;
                in_time
            };
            (vec![Arc::clone(&one_turn)], work)
        })
    };
    let made_early = told(vec![19, 1, 0]);
    tokio::time::sleep(3 * limit).await;
    assert_eq!(made_early.await, [Some(true), Some(true), Some(false)]);
}
