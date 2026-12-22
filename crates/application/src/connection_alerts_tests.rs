//! Decision 0196: deferred offline mails, planned-upgrade suppression, coalesce with edge, flap cooldown.

use std::time::Duration;

use weft_adapter_fakes::{
    ManualClock, MemoryActivity, MemoryMailer, MemoryRollouts, MemoryServers, TestTokens,
};
use weft_domain::{
    ALERT_LEASE, AgentReport, CloudKind, EdgeRecord, EmailAddress, OFFLINE_ALERT_AFTER, Rollout, ServerId,
    TeamId, Timestamp,
};
use weft_ports::{AlertStore, Clock, EdgeWritten, RolloutStore, ServerStore, TellsOfEdges};
use weft_testkit::block_on;

use crate::alerts::Alerts;
use crate::offline::{Offline, Told};

fn id(text: &str) -> ServerId {
    ServerId::parse(text).unwrap()
}

fn team() -> TeamId {
    TeamId::first()
}

fn call(store: &MemoryServers, clock: &ManualClock, server: &str) {
    let mut report = AgentReport::new("0.1.0", Some(2048));
    report.address = Some(match server {
        "srv_b" => [203, 0, 113, 2].into(),
        _ => [203, 0, 113, 1].into(),
    });
    assert!(block_on(store.seen(&id(server), &team(), &report, clock.now())).unwrap());
}

struct AlwaysUp;

impl weft_ports::UptimeProbe for AlwaysUp {
    async fn check(&self, _url: &str) -> weft_domain::Found {
        weft_domain::Found::Answered { status: 404, took_ms: 1 }
    }
}

struct World {
    servers: MemoryServers,
    activity: MemoryActivity,
    rollouts: MemoryRollouts,
    clock: ManualClock,
    mailer: MemoryMailer,
}

impl World {
    fn new() -> Self {
        let world = Self {
            servers: MemoryServers::default(),
            activity: MemoryActivity::default(),
            rollouts: MemoryRollouts::default(),
            clock: ManualClock::at(0),
            mailer: MemoryMailer::default(),
        };
        call(&world.servers, &world.clock, "srv_a");
        call(&world.servers, &world.clock, "srv_b");
        world.confirm();
        world
    }

    fn confirm(&self) {
        let address = EmailAddress::parse("ops@example.com").unwrap();
        let now = self.clock.now();
        block_on(self.activity.add_address(
            &team(),
            &address,
            "digest",
            now,
            now.plus(Duration::from_secs(3600)),
        ))
        .unwrap();
        assert!(block_on(self.activity.confirm("digest", now)).unwrap().is_some());
    }

    fn offline(&self) -> Offline<'_, MemoryServers, MemoryActivity, AlwaysUp, ManualClock, MemoryRollouts> {
        Offline {
            servers: &self.servers,
            activity: &self.activity,
            probe: &AlwaysUp,
            clock: &self.clock,
            rollouts: &self.rollouts,
        }
    }

    fn look(&self) -> Vec<Told> {
        block_on(self.offline().look()).unwrap().told
    }

    fn deliver(&self) -> usize {
        let tokens = TestTokens::default();
        let alerts = Alerts {
            store: &self.activity,
            mailer: Some(&self.mailer),
            tokens: &tokens,
            clock: &self.clock,
            public_url: "https://app.weft.test",
        };
        block_on(alerts.deliver()).unwrap().mails
    }

    fn subjects(&self) -> Vec<String> {
        self.mailer.sent().into_iter().map(|m| m.subject).collect()
    }

    fn due_alerts(&self) -> Vec<String> {
        block_on(self.activity.claim_alerts(self.clock.now(), ALERT_LEASE, 20))
            .unwrap()
            .into_iter()
            .map(|a| a.entry.what)
            .collect()
    }

    fn edge_standby_on_a(&self) {
        let record = EdgeRecord {
            team: team(),
            cloud: CloudKind::Hetzner,
            address_id: "ip-1".into(),
            address: "95.217.0.50".parse().unwrap(),
            region: None,
            holder: Some(id("srv_b")),
            standby: Some(id("srv_a")),
            revision: 0,
            since: Timestamp::from_millis(0),
            ending: None,
            names_left: None,
        };
        let on = weft_testkit::tells_of_servers::word(1, "on");
        assert!(matches!(
            block_on(self.servers.start_edge(&self.activity, &record, &on)).unwrap(),
            EdgeWritten::Done(_)
        ));
    }

    fn planned_upgrade(&self, at_secs: u64) {
        let mut rollout = Rollout::new("0.2.0", at_secs);
        rollout.took((&id("srv_a"), &team()), "0.1.0", at_secs);
        assert!(block_on(self.rollouts.save(&rollout, None)).unwrap().is_some());
    }
}

/// Keeps `srv_b` calling so only `srv_a` is judged offline.
fn keep_b(world: &World) {
    call(&world.servers, &world.clock, "srv_b");
}

#[test]
fn offline_under_debounce_sends_no_mail_and_recovery_sends_none() {
    let world = World::new();
    world.clock.advance(Duration::from_secs(120));
    keep_b(&world);
    assert_eq!(world.look().len(), 1, "activity marks offline after a minute");
    assert_eq!(world.deliver(), 0, "mail still waits for sustained quiet");
    assert!(world.subjects().is_empty());
    world.clock.advance(Duration::from_secs(60));
    call(&world.servers, &world.clock, "srv_a");
    keep_b(&world);
    assert_eq!(world.look().len(), 1, "back in the activity log");
    assert_eq!(world.deliver(), 0);
    assert!(world.subjects().is_empty(), "recovered inside the window: no offline or recovery mail");
}

#[test]
fn sustained_offline_mails_once_coalesced_with_edge_standby_loss() {
    let world = World::new();
    world.edge_standby_on_a();
    world.clock.advance(Duration::from_secs(120));
    keep_b(&world);
    assert_eq!(world.look().len(), 1);
    world.clock.advance(OFFLINE_ALERT_AFTER - Duration::from_secs(120) + Duration::from_secs(1));
    keep_b(&world);
    assert_eq!(world.deliver(), 1);
    let subjects = world.subjects();
    assert_eq!(subjects, ["Weft: srv_a went offline".to_owned()], "subject stays the offline line");
    let body = world.mailer.sent()[0].text.clone();
    assert!(body.contains("srv_a went offline"), "{body}");
    assert!(body.contains("nothing stands by for the edge address"), "coalesced in the body: {body}");
    assert_eq!(world.deliver(), 0, "mailed once");
}

#[test]
fn planned_agent_upgrade_suppresses_offline_and_edge_standby_mails() {
    let world = World::new();
    world.edge_standby_on_a();
    world.planned_upgrade(0);
    world.clock.advance(Duration::from_secs(120));
    keep_b(&world);
    assert_eq!(world.look().len(), 1, "activity still records offline");
    world.clock.advance(Duration::from_secs(300));
    keep_b(&world);
    assert_eq!(world.deliver(), 0);
    assert!(world.subjects().is_empty());
    assert!(world.due_alerts().is_empty(), "nothing was enqueued under planned maintenance");
}

#[test]
fn flap_cooldown_blocks_a_second_offline_mail() {
    let world = World::new();
    world.clock.advance(Duration::from_secs(240));
    keep_b(&world);
    assert_eq!(world.look().len(), 1);
    assert_eq!(world.deliver(), 1);
    call(&world.servers, &world.clock, "srv_a");
    keep_b(&world);
    assert_eq!(world.look().len(), 1);
    assert_eq!(world.deliver(), 1, "recovery of a mailed offline goes out");
    world.clock.advance(Duration::from_secs(120));
    keep_b(&world);
    assert_eq!(world.look().len(), 1, "offline again");
    world.clock.advance(Duration::from_secs(240));
    keep_b(&world);
    assert_eq!(world.deliver(), 0, "still inside the flap cooldown");
    assert_eq!(world.subjects().len(), 2, "only the first offline and its recovery");
}
