//! The `ServerStore` contract's case on the servers of many teams read at once.

use weft_domain::{AgentReport, Standing, Timestamp};
use weft_ports::ServerStore;

use super::{ours, server, team};

/// The servers of many teams at once are what each asked team's own `list` answers, retired and buried ones too, and no
/// other team's. The ids stand across the teams, so an order by id alone is another one.
pub async fn lists_the_servers_of_the_teams_asked_for(store: &impl ServerStore) {
    let at = Timestamp::from_millis(5);
    for (id, of) in [("srv_e", "team_a"), ("srv_c", "team_b"), ("srv_b", "team_a"), ("srv_a", "team_c")] {
        let report = AgentReport::new("0.1.0", Some(1024));
        assert!(store.seen(&server(id), &team(of), &report, at).await.unwrap());
    }
    let retired = server("srv_b");
    assert!(store.stand(&retired, Standing::Active, Standing::Draining, true).await.unwrap());
    assert!(store.retire(&retired).await.unwrap());
    assert!(store.bury(&server("srv_d"), &team("team_c"), at).await.unwrap());

    let mut one_by_one = store.list(&ours()).await.unwrap();
    one_by_one.extend(store.list(&team("team_c")).await.unwrap());
    let stand: Vec<_> = one_by_one.iter().map(|r| (r.id.as_str(), r.standing)).collect();
    let (active, retired) = (Standing::Active, Standing::Retired);
    assert_eq!(stand, [("srv_b", retired), ("srv_e", active), ("srv_a", active), ("srv_d", retired)]);

    let asked = ["team_c", "team_a", "team_none", "team_c"].map(team);
    let read = store.list_of(&asked).await.unwrap();
    assert_eq!(read, one_by_one, "by team, each once, the retired too, and none of team_b's");
    assert_eq!(store.list_of(&[team("team_none")]).await.unwrap(), [], "a team without one has none");
    assert_eq!(store.list_of(&[]).await.unwrap(), [], "no team asked for is no server");
}
