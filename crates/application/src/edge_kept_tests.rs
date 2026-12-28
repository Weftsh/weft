//! When a team is told that the address of its edge is kept, and what holds that up.

use std::slice::from_ref;

use weft_adapter_fakes::{MemoryActivity, MemoryServers};
use weft_domain::{AgentReport, CloudKind, EmailAddress, ServerId};
use weft_ports::{ActivityStore, AlertStore, EdgeStore, EdgeWritten, ServerStore};
use weft_testkit::block_on;

use super::*;

/// When edge mode was turned off.
const OFF: Timestamp = Timestamp::from_millis(600_000);

fn after(minutes: u64) -> Timestamp {
    OFF.plus(Duration::from_secs(minutes * 60))
}

#[derive(Default)]
struct World {
    servers: MemoryServers,
    activity: MemoryActivity,
    /// What the last pass kept.
    kept: BTreeMap<TeamId, EdgeKept>,
}

impl World {
    /// `team`, whose alerts are mailed, with its edge on `server`, on still, and kept for `names` names.
    fn edge(&mut self, team: &str, server: &str, names: usize) -> EdgeRecord {
        let (team, server) = (TeamId::parse(team).unwrap(), ServerId::parse(server).unwrap());
        let to = EmailAddress::parse("ops@example.com").unwrap();
        let until = Timestamp::from_millis(1_000);
        let zero = Timestamp::from_millis(0);
        block_on(self.activity.add_address(&team, &to, server.as_str(), zero, until)).unwrap();
        assert!(block_on(self.activity.confirm(server.as_str(), zero)).unwrap().is_some());
        let report = AgentReport::new("0.1.0", Some(2048));
        assert!(block_on(self.servers.seen(&server, &team, &report, zero)).unwrap());
        let edge = EdgeRecord {
            team,
            cloud: CloudKind::Hetzner,
            address_id: format!("ip-{server}"),
            address: "95.217.0.50".parse().unwrap(),
            region: None,
            holder: Some(server),
            standby: None,
            routes: Default::default(),
            revision: 0,
            since: zero,
            ending: None,
            names_left: None,
            read_at: None,
        };
        self.keeps(block_on(self.servers.start_edge(&edge)).unwrap(), names)
    }

    fn turned_off(&mut self, team: &str, server: &str, names: usize) -> EdgeRecord {
        let edge = self.edge(team, server, names);
        self.keeps(block_on(self.servers.end_edge(&edge.team, edge.revision, OFF)).unwrap(), names)
    }

    fn keeps(&mut self, written: EdgeWritten, names: usize) -> EdgeRecord {
        let EdgeWritten::Done(edge) = written else { panic!("{written:?}") };
        self.kept.insert(edge.team.clone(), EdgeKept { names, revision: edge.revision });
        *edge
    }

    fn tell(&self, now: Timestamp) -> KeptTold {
        block_on(tell_kept(&self.servers, &self.activity, &self.kept, now)).unwrap()
    }

    fn said(&self, team: &TeamId) -> Vec<Activity> {
        block_on(self.activity.recent(team, 100)).unwrap()
    }

    /// What is in the outbox by `now`, each claimed for good.
    fn mailed(&self, now: Timestamp) -> Vec<Activity> {
        let due = block_on(self.activity.claim_alerts(now, Duration::from_secs(1 << 30), 100)).unwrap();
        due.into_iter().map(|alert| alert.entry).collect()
    }
}

#[test]
fn a_team_is_told_once_ten_minutes_after_it_turned_edge_mode_off_and_by_mail() {
    let mut world = World::default();
    let edge = world.turned_off("team_a", "srv_a", 2);
    assert_eq!(world.tell(after(9)), KeptTold::default());
    assert_eq!((world.said(&edge.team), world.mailed(after(9))), (vec![], vec![]));
    assert_eq!(world.tell(after(10)).told, from_ref(&edge.team));
    let (what, why) = not_given_back(&edge, 2);
    let (team, by) = (edge.team.clone(), "edge".to_owned());
    let entry = Activity { team, at: after(10), by, what, why, done: false };
    assert_eq!(world.said(&edge.team), from_ref(&entry));
    assert_eq!(world.mailed(after(10)), [entry]);
    // Fewer names lead there by now, which is no second thing to tell.
    world.kept.get_mut(&edge.team).unwrap().names = 1;
    for minutes in [11, 60] {
        assert_eq!(world.tell(after(minutes)), KeptTold::default());
    }
    assert_eq!((world.said(&edge.team).len(), world.mailed(after(60))), (1, vec![]));
}

#[test]
fn a_telling_that_fails_holds_up_no_other_teams_and_the_next_pass_tries_again() {
    let mut world = World::default();
    let one = world.turned_off("team_a", "srv_a", 1);
    let other = world.turned_off("team_b", "srv_b", 1);
    world.activity.refuse_for(&one.team);
    let KeptTold { told, failed } = world.tell(after(10));
    assert_eq!(told, from_ref(&other.team));
    assert_eq!(failed.iter().map(|(team, _)| team).collect::<Vec<_>>(), [&one.team]);
    assert_eq!((world.said(&one.team).len(), world.said(&other.team).len()), (0, 1));
    world.activity.refuse_for(&TeamId::parse("team_c").unwrap());
    assert_eq!(world.tell(after(11)), KeptTold { told: vec![one.team.clone()], failed: vec![] });
    assert_eq!((world.said(&one.team).len(), world.said(&other.team).len()), (1, 1));
}

#[test]
fn an_edge_that_is_on_and_one_the_pass_read_before_it_changed_tell_nobody() {
    let mut world = World::default();
    let on = world.edge("team_a", "srv_a", 1);
    let since = world.edge("team_b", "srv_b", 1);
    let ended = block_on(world.servers.end_edge(&since.team, since.revision, OFF)).unwrap();
    assert!(matches!(ended, EdgeWritten::Done(_)), "{ended:?}");
    assert_eq!(world.tell(after(60)), KeptTold::default());
    assert_eq!((world.said(&on.team), world.said(&since.team)), (vec![], vec![]));
}
