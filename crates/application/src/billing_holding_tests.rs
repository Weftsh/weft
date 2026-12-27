//! Whether a team may add a server, asked for one team as a person adds one and for many as the autoscaler looks after
//! their pools: the same answer, whatever its servers are.

use weft_domain::{CloudKind, PlanStanding};
use weft_testkit::billing_store::save;

use super::*;

/// How a server of the team's is held.
#[derive(Debug, Clone, Copy)]
enum Is {
    CalledIn,
    Retired,
    /// Over SSH, and not installed yet.
    Connected,
    ConnectedAndCalledIn,
    /// In a cloud, and not called in.
    Made,
}

impl World {
    async fn holds(&self, team: &TeamId, server: &str, is: Is) {
        let (id, now) = (ServerId::parse(server).unwrap(), self.clock.now());
        if matches!(is, Is::CalledIn | Is::Retired | Is::ConnectedAndCalledIn) {
            let report = AgentReport::new("0.1.0", Some(4096));
            assert!(self.servers.seen(&id, team, &report, now).await.unwrap());
        }
        match is {
            Is::CalledIn => {}
            Is::Retired => {
                assert!(self.servers.stand(&id, Standing::Active, Standing::Draining, false).await.unwrap());
                assert!(self.servers.retire(&id).await.unwrap());
            }
            Is::Connected | Is::ConnectedAndCalledIn => {
                let connection = ServerConnection {
                    id,
                    team: team.clone(),
                    target: SshTarget::parse("203.0.113.9", None, None).unwrap(),
                    key: None,
                    host_key: None,
                    keep_key: true,
                    key_mark: 0,
                    created_at: now,
                };
                self.servers.connect(connection, None).await.unwrap().unwrap();
            }
            Is::Made => {
                let made = CloudServer {
                    id,
                    team: team.clone(),
                    kind: CloudKind::Hetzner,
                    machine: None,
                    region: "fra1".to_owned(),
                    created_at: now,
                    size: None,
                    price: None,
                };
                self.clouds.created(made).await.unwrap();
            }
        }
    }
}

#[test]
fn a_pass_over_many_teams_judges_each_as_a_person_who_adds_a_server_is() {
    use Is::{CalledIn, Connected, ConnectedAndCalledIn, Made, Retired};
    use PlanStanding::{Active, Lapsed, PastDue};
    let two = Ok(server_cap(PlanStanding::None));
    let third = Err(PlanError::NeedsPlan(NeedsPlan::ThirdServer));
    let cases: [(&str, Option<PlanStanding>, &[Is], _); 10] = [
        ("on", Some(Active), &[CalledIn, CalledIn, CalledIn], Ok(None)),
        ("past_due", Some(PastDue), &[CalledIn, CalledIn, CalledIn], Ok(None)),
        ("lapsed", Some(Lapsed), &[], Err(PlanError::NeedsPlan(NeedsPlan::Lapsed))),
        ("one", None, &[CalledIn], two.clone()),
        ("two", None, &[CalledIn, CalledIn], third.clone()),
        ("retired", None, &[CalledIn, Retired], two.clone()),
        ("connected", None, &[CalledIn, Connected], third.clone()),
        ("both", None, &[ConnectedAndCalledIn], two),
        ("made", None, &[CalledIn, Made], third.clone()),
        ("nothing_paid", Some(PlanStanding::Incomplete), &[CalledIn, Connected], third),
    ];
    let world = World::new();
    let team = |name: &str| TeamId::parse(&format!("team_{name}")).unwrap();
    block_on(async {
        for (name, standing, servers, _) in &cases {
            if let Some(standing) = *standing {
                save(&world.store, &TeamBilling { standing, ..TeamBilling::new(team(name)) }).await;
            }
            for (i, is) in servers.iter().enumerate() {
                world.holds(&team(name), &format!("srv_{name}_{i}"), *is).await;
            }
        }
        let teams: Vec<TeamId> = cases.iter().map(|(name, ..)| team(name)).collect();
        let (clouds, servers) = (&world.clouds, &world.servers);
        let rows = PoolRows::read(clouds, servers, &world.activity, &world.clock, &teams).await.unwrap();
        let mut plans = world.plan().with_plans(rows, &teams).await.unwrap().plans.unwrap();
        for (name, _, _, expected) in cases {
            assert_eq!(plans.remove(&team(name)), Some(expected.clone()), "{name}, in a pass");
            assert_eq!(world.plan().may_add_server(&team(name)).await, expected, "{name}, by itself");
        }
    });
}
