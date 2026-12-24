//! Which server's word on its certificates leads a moving app's visitors to its new server (decision 0071,
//! `specs/tla/MovedCertificates.tla`), and what a word costs that leads none.

use super::*;

const NAMES: [&str; 3] = ["shop.example.com", "shop-1757ems0.weft.test", "main--shop-1757ems0.preview.test"];

impl Plane {
    /// `server`'s word that it has a certificate for each of `hosts`: whether anything of the team's changed by it.
    async fn has(&self, server: &str, hosts: &[&str]) -> bool {
        let changes = self.state.changes.subscribe_all();
        let active =
            |host: &&str| json!({"host": host, "state": "active", "not_after": 9_000_000_000_000_u64});
        let tls: Vec<Value> = hosts.iter().map(active).collect();
        let word = json!({"server": server, "apps": [], "tls": tls});
        let (status, kept) = agent(&self.app, "/v1/agent/apps", word).await;
        assert_eq!(status, StatusCode::OK, "{kept}");
        changes.has_changed().unwrap()
    }

    async fn is_led(&self, id: &MoveId) -> bool {
        self.state.servers.find_move(id).await.unwrap().unwrap().led_at.is_some()
    }
}

#[tokio::test]
async fn the_new_servers_word_leads_the_move_in_that_call_and_the_teams_held_claims_look_again() {
    let plane = plane().await;
    let id = plane.drain().await;
    assert!(!plane.has("srv_1", &NAMES).await);
    plane.says("srv_2", &id, "staged").await;
    assert!(!plane.has("srv_1", &[]).await, "its router names no host of an app it is handing over");
    plane.says("srv_1", &id, "stopped").await;
    assert_eq!(plane.phase(&id).await, MovePhase::Switched);
    assert!(!plane.has("srv_2", &[]).await);
    let turns = crate::moving::step_every_team(&plane.state).await;
    assert_eq!((turns, plane.is_led(&id).await), (vec![(TeamId::first(), Ok(false))], false));
    assert!(!plane.has("srv_1", &NAMES).await, "it has read the switch");
    for lacks in NAMES {
        let others: Vec<&str> = NAMES.into_iter().filter(|name| *name != lacks).collect();
        assert!(!plane.has("srv_2", &others).await, "{lacks}");
        let turns = crate::moving::step_every_team(&plane.state).await;
        assert_eq!((turns, plane.is_led(&id).await), (vec![(TeamId::first(), Ok(false))], false), "{lacks}");
    }
    assert!(plane.has("srv_2", &NAMES).await, "the held claims look again");
    assert!(plane.is_led(&id).await);
    assert!(!plane.has("srv_2", &NAMES).await, "led once");
}

#[tokio::test]
async fn the_loop_leads_a_move_whose_old_server_went_quiet_and_a_word_does_not() {
    let plane = plane().await;
    let id = plane.drain().await;
    plane.has("srv_1", &NAMES).await;
    plane.says("srv_2", &id, "staged").await;
    plane.says("srv_1", &id, "stopped").await;
    plane.clock.advance(Duration::from_secs(30));
    plane.says("srv_2", &id, "running").await;
    assert!(!plane.has("srv_2", &[]).await);
    assert!(!plane.is_led(&id).await);
    let turns = crate::moving::step_every_team(&plane.state).await;
    assert_eq!((turns, plane.is_led(&id).await), (vec![(TeamId::first(), Ok(true))], true));
}

/// The team's moves are asked for, in one read, and nothing else is.
#[tokio::test]
async fn a_word_from_a_server_no_move_goes_to_asks_for_no_more_than_the_moves() {
    let plane = plane().await;
    let reads = || (plane.state.servers.looks(), plane.state.servers.whole_reads());
    let before = reads();
    plane.has("srv_1", &NAMES).await;
    let with_no_move = (reads().0 - before.0, reads().1 - before.1);
    let id = plane.drain().await;
    plane.says("srv_2", &id, "staged").await;
    plane.says("srv_1", &id, "stopped").await;
    let before = reads();
    plane.has("srv_1", &NAMES).await;
    assert_eq!((reads().0 - before.0, reads().1 - before.1), with_no_move, "srv_1 is the one it leaves");
    assert_eq!(with_no_move, (0, 0));
}
