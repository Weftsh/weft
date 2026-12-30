use weft_adapter_fakes::{MemoryDeployments, MemoryServers};
use weft_domain::{
    AccessPolicy, AgentReport, Placement, ProductionAlias, ProjectId, ProjectSlug, RepoRef, Revision,
    RevisionId, RevisionStatus, ServerId, TeamId,
};
use weft_ports::DeploymentStore;
use weft_testkit::block_on;

use super::*;

const NOW: Timestamp = Timestamp::from_millis(600_000);

#[derive(Default)]
struct World {
    deployments: MemoryDeployments,
    servers: MemoryServers,
}

fn shop() -> Project {
    Project {
        id: ProjectId::parse("prj_shop").unwrap(),
        team: TeamId::parse("team_a").unwrap(),
        name: ProjectSlug::parse("shop").unwrap(),
        repo: RepoRef::parse("acme/shop").unwrap(),
        root: None,
        access: AccessPolicy::default(),
        freeze: weft_domain::FreezePolicy::default(),
        memory: weft_domain::MemoryFigures::default(),
        firewall: weft_domain::Firewall::default(),
        production_branch: "main".to_owned(),
        branch_previews_enabled: true,
        auto_deploy: true,
        deploy_paths: Default::default(),
        worker_only: false,
        uptime_alerts_enabled: true,
        uptime_recovery_alerts: true,
        downtime_alert_delay_seconds: None,
        pause_alerts_during_deploy: None,
        imported_from: None,
        stopped: None,
        stops: 0,
        build: Default::default(),
        created_at: Timestamp::from_millis(0),
    }
}

impl World {
    /// The records for `domain`, as `kind name value`, with names published or not.
    fn records(&self, domain: &str, published: bool) -> Vec<String> {
        let records = DomainRecords {
            deployments: &self.deployments,
            servers: &self.servers,
            platform_domain: "weft.app",
            published,
        };
        let domain = CustomDomain::parse(domain, &[]).unwrap();
        let found = block_on(records.of(&shop(), vec![domain], NOW)).unwrap();
        let (_, records) = found.into_iter().next().unwrap();
        records.iter().map(|r| format!("{} {} {}", r.kind.as_str(), r.name, r.value)).collect()
    }

    fn live(&self) {
        let revision = RevisionId::parse("rev_1").unwrap();
        block_on(self.deployments.add_revision(Revision {
            id: revision.clone(),
            project: shop().id,
            branch: "main".to_owned(),
            environment: weft_domain::EnvTarget::Production,
            commit: None,
            commit_message: None,
            status: RevisionStatus::Ready,
            failure: None,
            warnings: Vec::new(),
            running: None,
            smoke: None,
            github: None,
            promoted_from: None,
            stops: 0,
            removed: None,
            created_at: Timestamp::from_millis(0),
        }))
        .unwrap();
        let mut alias = ProductionAlias::default();
        alias.promote(&revision, RevisionStatus::Ready, 0).unwrap();
        block_on(self.deployments.save_alias(&shop().id, &alias, 0)).unwrap();
    }

    /// A server of team_a whose agent last called `ago` ms before `NOW`, saying it is at `address`.
    fn server(&self, id: &str, address: &str, ago: u64) {
        let mut report = AgentReport::new("0.1.0", Some(4096));
        report.address = Some(address.parse().unwrap());
        let (server, team) = (ServerId::parse(id).unwrap(), TeamId::parse("team_a").unwrap());
        block_on(self.servers.seen(&server, &team, &report, Timestamp::from_millis(NOW.as_millis() - ago)))
            .unwrap();
    }

    fn place_production(&self, server: &str) {
        let server = ServerId::parse(server).unwrap();
        let placement = Placement {
            project: shop().id,
            environment: EnvTarget::Production,
            server,
            memory_mb: 256,
            placed_at: NOW,
        };
        block_on(self.servers.place(placement)).unwrap();
    }
}

#[test]
fn a_domain_under_its_zone_gets_a_cname_to_productions_name_wherever_production_runs() {
    let world = World::default();
    let host = format!("shop-{}.weft.app", weft_domain::project_scope(&shop().id));
    assert_eq!(world.records("www.shop.example", true), [format!("CNAME www {host}")]);
    world.server("srv_a", "95.217.0.1", 0);
    world.place_production("srv_a");
    world.live();
    assert_eq!(world.records("www.shop.example", true), [format!("CNAME www {host}")]);
}

#[test]
fn an_apex_gets_the_address_of_the_server_production_is_placed_on_and_no_other() {
    let world = World::default();
    world.server("srv_a", "95.217.0.1", 0);
    world.server("srv_b", "95.217.0.2", 0);
    world.place_production("srv_b");
    world.live();
    assert_eq!(world.records("shop.example", true), ["A @ 95.217.0.2"]);
}

#[test]
fn every_domain_gets_an_address_when_weft_publishes_no_names() {
    let world = World::default();
    world.server("srv_a", "10.0.0.5", 0);
    world.place_production("srv_a");
    assert_eq!(world.records("www.shop.example", false), ["A www 10.0.0.5"]);
}

#[test]
fn live_production_placed_nowhere_is_reached_at_each_online_server_as_its_name_is() {
    let world = World::default();
    world.server("srv_a", "95.217.0.1", 0);
    world.server("srv_gone_quiet", "95.217.0.9", 120_000);
    world.live();
    assert_eq!(world.records("shop.example", true), ["A @ 95.217.0.1"]);
}

#[test]
fn nothing_is_pointed_at_before_production_is_placed_or_live() {
    let world = World::default();
    world.server("srv_a", "95.217.0.1", 0);
    assert!(world.records("shop.example", true).is_empty());
    assert!(world.records("www.shop.example", false).is_empty());
}

#[test]
fn a_move_names_only_the_domains_reached_by_address_with_the_address_they_move_to() {
    let world = World::default();
    let records = DomainRecords {
        deployments: &world.deployments,
        servers: &world.servers,
        platform_domain: "weft.app",
        published: true,
    };
    let domains = ["shop.example", "www.shop.example"].map(|d| CustomDomain::parse(d, &[]).unwrap());
    let to = Some("95.217.0.2".parse().unwrap());
    let shown = |found: Vec<(CustomDomain, Vec<DnsRecord>)>| -> Vec<String> {
        let line =
            |d: &CustomDomain, r: &DnsRecord| format!("{d}: {} {} {}", r.kind.as_str(), r.name, r.value);
        found.iter().flat_map(|(d, records)| records.iter().map(move |r| line(d, r))).collect()
    };
    assert_eq!(shown(records.to_repoint(&shop(), domains.to_vec(), to)), ["shop.example: A @ 95.217.0.2"]);
    let unpublished = DomainRecords { published: false, ..records };
    assert_eq!(
        shown(unpublished.to_repoint(&shop(), domains.to_vec(), to)),
        ["shop.example: A @ 95.217.0.2", "www.shop.example: A www 95.217.0.2"]
    );
    let nowhere = unpublished.to_repoint(&shop(), domains.to_vec(), None);
    assert_eq!(nowhere.len(), 2, "both still named, with nothing to point at yet");
    assert!(nowhere.iter().all(|(_, records)| records.is_empty()));
}

/// From the moment production's move is booked, an apex says the address it moves to: the record a person changes
/// (decision 0071). A move that was cancelled, or another app's, changes nothing.
#[test]
fn an_apex_says_the_address_production_is_moving_to_from_the_booking() {
    use weft_domain::{Move, MoveCause, MoveEvent, MoveId, MovePhase};
    use weft_ports::MoveStore;

    let world = World::default();
    world.server("srv_a", "95.217.0.1", 0);
    world.server("srv_b", "95.217.0.2", 0);
    world.place_production("srv_a");
    world.live();
    let booking = |id: &str| Move {
        id: MoveId::parse(id).unwrap(),
        team: TeamId::parse("team_a").unwrap(),
        project: shop().id,
        environment: EnvTarget::Production,
        from: ServerId::parse("srv_a").unwrap(),
        to: ServerId::parse("srv_b").unwrap(),
        memory_mb: 512,
        phase: MovePhase::Booked,
        cause: MoveCause::Drain,
        booked_at: NOW,
        changed_at: NOW,
        names_at: None,
        led_at: None,
        why: None,
    };
    assert!(block_on(world.servers.book(booking("mov_1"))).unwrap());
    assert_eq!(world.records("shop.example", true), ["A @ 95.217.0.2"], "booked");
    let cancel = MoveEvent::Cancel;
    assert!(block_on(world.servers.advance(&MoveId::parse("mov_1").unwrap(), cancel, NOW, None)).unwrap());
    assert_eq!(world.records("shop.example", true), ["A @ 95.217.0.1"], "cancelled: production stays");
}

#[test]
fn an_apex_gets_the_edge_address_while_edge_mode_is_on_wherever_production_runs() {
    use weft_ports::{EdgeStore, EdgeWritten};
    let world = World::default();
    world.server("srv_a", "95.217.0.1", 0);
    world.server("srv_b", "95.217.0.2", 0);
    let record = weft_domain::EdgeRecord {
        team: shop().team,
        cloud: weft_domain::CloudKind::Hetzner,
        address_id: "ip-1".into(),
        address: "95.217.0.50".parse().unwrap(),
        region: None,
        holder: Some(ServerId::parse("srv_a").unwrap()),
        standby: Some(ServerId::parse("srv_b").unwrap()),
        routes: Default::default(),
        revision: 0,
        since: NOW,
        ending: None,
        names_left: None,
        read_at: None,
    };
    let EdgeWritten::Done(started) = block_on(world.servers.start_edge(&record)).unwrap() else { panic!() };
    assert_eq!(world.records("shop.example", true), ["A @ 95.217.0.50"], "before production runs anywhere");
    world.place_production("srv_b");
    world.live();
    assert_eq!(world.records("shop.example", true), ["A @ 95.217.0.50"]);
    let host = format!("shop-{}.weft.app", weft_domain::project_scope(&shop().id));
    assert_eq!(world.records("www.shop.example", true), [format!("CNAME www {host}")], "follows the name");
    block_on(world.servers.end_edge(&started.team, started.revision, NOW)).unwrap();
    assert_eq!(world.records("shop.example", true), ["A @ 95.217.0.2"], "turned off");
}
