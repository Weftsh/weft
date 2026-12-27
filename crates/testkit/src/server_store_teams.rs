//! The `ServerStore` contract's case on where one team's apps are placed: whose server it is decides, never whose app.

use weft_domain::{EnvTarget, Timestamp};
use weft_ports::ServerStore;

use super::{ours, placement, seen, server, team};

/// Two teams whose apps stand between each other's in the order of `placements`. `srv_quiet` is buried with an app on
/// it, so it is a retired server that has one; `srv_new` has no record yet, so it is no team's.
pub async fn lists_the_placements_on_a_teams_own_servers_alone(store: &impl ServerStore) {
    use EnvTarget::{Preview, Production};
    seen(store, "srv_a").await;
    let at = Timestamp::from_millis(1);
    let theirs = team("team_b");
    let report = weft_domain::AgentReport::new("0.1.0", Some(4096));
    store.seen(&server("srv_b"), &theirs, &report, at).await.unwrap();
    let placed = [
        placement("prj_4", Production, "srv_quiet", 1),
        placement("prj_3", Production, "srv_b", 2),
        placement("prj_2", Production, "srv_a", 3),
        placement("prj_2", Preview, "srv_b", 4),
        placement("prj_1", Production, "srv_b", 5),
        placement("prj_0", Preview, "srv_a", 6),
        placement("prj_5", Production, "srv_new", 7),
    ];
    for one in &placed {
        assert_eq!(store.place(one.clone()).await.unwrap().as_ref(), Some(one));
    }
    assert!(store.bury(&server("srv_quiet"), &ours(), at).await.unwrap());

    let [quiet, last, production, preview, first, zeroth, _] = placed;
    let own = [zeroth, production, quiet];
    assert_eq!(store.placements_in(&ours()).await.unwrap(), own, "a retired server's too, by project");
    let others = [first, preview, last];
    assert_eq!(store.placements_in(&theirs).await.unwrap(), others, "whoever else has an app of the project");
    assert_eq!(store.placements_in(&team("team_c")).await.unwrap(), [], "a team with nothing");
}
