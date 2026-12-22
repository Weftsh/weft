use weft_adapter_fakes::MemoryChangeFeed;

use super::*;

fn team(id: &str) -> TeamId {
    TeamId::parse(id).unwrap()
}

#[tokio::test]
async fn a_change_moves_the_teams_counter_and_no_other() {
    let changes = Changes::default();
    let (shop, blog) =
        (changes.counters.subscribe(&team("team_shop")), changes.counters.subscribe(&team("team_blog")));
    changes.announce(Some(&team("team_shop"))).await;
    assert!(shop.has_changed().unwrap());
    assert!(!blog.has_changed().unwrap());
    changes.announce(None).await;
    assert!(blog.has_changed().unwrap());
}

#[tokio::test]
async fn a_change_on_another_control_plane_reaches_a_claim_held_here() {
    let store = MemoryChangeFeed::default();
    let (here, there) =
        (Changes::shared(store.clone()).await.unwrap(), Changes::shared(store).await.unwrap());
    let waiting = here.counters.subscribe(&team("team_shop"));
    there.announce(Some(&team("team_shop"))).await;
    assert!(waiting.has_changed().unwrap());
}

#[tokio::test]
async fn a_change_of_any_team_here_or_on_another_control_plane_moves_the_counter_of_everything() {
    let store = MemoryChangeFeed::default();
    let (here, there) =
        (Changes::shared(store.clone()).await.unwrap(), Changes::shared(store).await.unwrap());
    let mut everything = here.subscribe_all();
    here.announce(Some(&team("team_shop"))).await;
    assert!(everything.has_changed().unwrap(), "a team nobody waits on still moves it");
    everything.mark_unchanged();
    there.announce(Some(&team("team_blog"))).await;
    assert!(everything.has_changed().unwrap(), "heard from the other control plane");
}

#[tokio::test]
async fn stopping_wakes_every_held_claim() {
    let changes = Changes::default();
    let waiting = changes.counters.subscribe(&team("team_shop"));
    changes.close();
    assert!(waiting.has_changed().unwrap() && changes.closing());
}

#[tokio::test]
async fn forgets_a_team_once_no_claim_waits_on_it() {
    let changes = Changes::default();
    drop(changes.counters.subscribe(&team("team_shop")));
    let _blog = changes.counters.subscribe(&team("team_blog"));
    let teams = changes.counters.teams.lock().unwrap();
    assert_eq!(teams.keys().cloned().collect::<Vec<_>>(), [team("team_blog")]);
}

fn server(id: &str) -> ServerId {
    ServerId::parse(id).unwrap()
}

/// As a tenant of a shared control plane would, with one server's key: each claim it holds would have the team's
/// routing table made again at every change the same tenant makes.
#[tokio::test(start_paused = true)]
async fn one_claim_of_a_server_looks_again_at_a_change_however_many_it_holds() {
    let (changes, team) = (Changes::default(), team("team_shop"));
    let looked = Arc::new(Mutex::new(Vec::new()));
    for n in 0..50 {
        let (hold, looked) =
            (changes.hold(&team, &server("srv_1"), HeldFor::Work, Duration::from_secs(20)), looked.clone());
        tokio::spawn(async move {
            if hold.again(None).await.is_some() {
                looked.lock().unwrap().push(n);
            }
        });
    }
    tokio::task::yield_now().await;
    assert_eq!(changes.held(&team), 1);
    changes.announce(Some(&team)).await;
    tokio::time::sleep(Duration::from_secs(21)).await;
    assert_eq!(*looked.lock().unwrap(), [49], "the newest");
    assert_eq!(changes.held(&team), 0);
}

#[tokio::test(start_paused = true)]
async fn claims_of_other_servers_and_for_other_things_keep_their_places() {
    let (changes, team, hold_for) = (Changes::default(), team("team_shop"), Duration::from_secs(20));
    let holds = [("srv_1", HeldFor::Work), ("srv_1", HeldFor::Deliveries), ("srv_2", HeldFor::Work)]
        .map(|(id, held)| changes.hold(&team, &server(id), held, hold_for));
    changes.announce(Some(&team)).await;
    for hold in holds {
        assert!(hold.again(None).await.is_some());
    }
}

/// Two agents with one server's key would otherwise take the place from each other as fast as they can ask.
#[tokio::test(start_paused = true)]
async fn a_claim_whose_place_was_taken_is_answered_as_its_hold_runs_out_or_the_control_plane_stops() {
    let (changes, team, started) = (Changes::default(), team("team_shop"), Instant::now());
    let take = || changes.hold(&team, &server("srv_1"), HeldFor::Work, Duration::from_secs(20));
    let (older, _newer) = (take(), take());
    assert!(older.again(None).await.is_none());
    assert_eq!(started.elapsed(), Duration::from_secs(20));
    let (older, _newer) = (take(), take());
    changes.close();
    assert!(older.again(None).await.is_none());
    assert_eq!(started.elapsed(), Duration::from_secs(20), "at once, as it stops");
}

#[tokio::test(start_paused = true)]
async fn a_hold_looks_again_when_something_comes_due_and_ends_when_it_runs_out() {
    let (changes, started) = (Changes::default(), Instant::now());
    let hold =
        changes.hold(&team("team_shop"), &server("srv_1"), HeldFor::Deliveries, Duration::from_secs(20));
    let hold = hold.again(Some(started + Duration::from_secs(5))).await.expect("due before it runs out");
    assert_eq!(started.elapsed(), Duration::from_secs(5));
    assert!(hold.again(Some(started + Duration::from_secs(60))).await.is_none());
    assert_eq!(started.elapsed(), Duration::from_secs(20));
}
