//! The `ChangeFeed` contract: `weft_testkit::change_feed_contract!(((one, other), guard))`, two handles on one
//! store, as two control planes sharing it hold them (decision 0043).

use std::sync::{Arc, Mutex};

use weft_domain::TeamId;
use weft_ports::{ChangeFeed, Heard, Listening};

use crate::run::{beside, eventually};

fn team(id: &str) -> TeamId {
    TeamId::parse(id).unwrap()
}

/// A listener, which hears only while a case waits for it to: nothing runs it on the side.
struct Listener {
    heard: Arc<Mutex<Vec<Heard>>>,
    listening: Listening,
}

impl Listener {
    async fn hears(&mut self, news: Heard) {
        let what = format!("{news:?}");
        let heard = || self.heard.lock().unwrap().contains(&news);
        beside(self.listening.as_mut(), eventually(&what, heard)).await;
    }
}

/// Starts listening on `feed`.
async fn listening(feed: &impl ChangeFeed) -> Listener {
    let heard = Arc::new(Mutex::new(Vec::new()));
    let kept = Arc::clone(&heard);
    let listening = feed.listen(Arc::new(move |news| kept.lock().unwrap().push(news))).await.unwrap();
    Listener { heard, listening }
}

pub async fn another_control_plane_hears_a_teams_change<F: ChangeFeed>(feeds: &(F, F)) {
    let (one, other) = feeds;
    let mut listener = listening(other).await;
    one.announce(Some(&team("team_shop"))).await.unwrap();
    listener.hears(Heard::Team(team("team_shop"))).await;
    assert!(
        !listener.heard.lock().unwrap().contains(&Heard::Team(team("team_blog"))),
        "only the team announced"
    );
}

pub async fn its_own_listener_hears_it_too<F: ChangeFeed>(feeds: &(F, F)) {
    let (one, _) = feeds;
    let mut listener = listening(one).await;
    one.announce(Some(&team("team_shop"))).await.unwrap();
    listener.hears(Heard::Team(team("team_shop"))).await;
}

pub async fn a_change_of_no_one_team_is_heard_by_everyone<F: ChangeFeed>(feeds: &(F, F)) {
    let (one, other) = feeds;
    let (mut here, mut there) = (listening(one).await, listening(other).await);
    one.announce(None).await.unwrap();
    here.hears(Heard::Everyone).await;
    there.hears(Heard::Everyone).await;
}

pub async fn every_announcement_is_heard_in_turn<F: ChangeFeed>(feeds: &(F, F)) {
    let (one, other) = feeds;
    let mut listener = listening(other).await;
    for id in ["team_a", "team_b", "team_c"] {
        one.announce(Some(&team(id))).await.unwrap();
    }
    for id in ["team_a", "team_b", "team_c"] {
        listener.hears(Heard::Team(team(id))).await;
    }
}

#[macro_export]
macro_rules! change_feed_contract {
    (async $make:expr, $run:path) => {
        mod change_feed_contract {
            #[allow(unused_imports)]
            use super::*;
            $crate::__contract_cases!(change_feed; async $make, $run; another_control_plane_hears_a_teams_change,
                its_own_listener_hears_it_too, a_change_of_no_one_team_is_heard_by_everyone,
                every_announcement_is_heard_in_turn);
        }
    };
    ($make:expr) => {
        mod change_feed_contract {
            #[allow(unused_imports)]
            use super::*;
            $crate::__contract_cases!(change_feed; sync $make; another_control_plane_hears_a_teams_change,
                its_own_listener_hears_it_too, a_change_of_no_one_team_is_heard_by_everyone,
                every_announcement_is_heard_in_turn);
        }
    };
}
