use weft_adapter_fakes::{MemoryAbuse, MemoryDeployments, MemoryDns, MemoryProjects, MemoryServers};
use weft_domain::{
    AccessPolicy, AgentReport, ProductionAlias, Project, ProjectSlug, RepoRef, Revision, RevisionId,
    RevisionStatus,
};
use weft_testkit::block_on;

use super::*;

const OURS: OurDomains<'static> = OurDomains { platform: "weft.app", previews: "weft.page" };
const NOW: Timestamp = Timestamp::from_millis(600_000);

#[derive(Default)]
struct World {
    projects: MemoryProjects,
    deployments: MemoryDeployments,
    servers: MemoryServers,
    dns: MemoryDns,
    abuse: MemoryAbuse,
}

impl World {
    fn names(
        &self,
        private: bool,
    ) -> Names<'_, MemoryProjects, MemoryDeployments, MemoryServers, MemoryDns, MemoryAbuse> {
        Names {
            projects: &self.projects,
            deployments: &self.deployments,
            servers: &self.servers,
            dns: &self.dns,
            abuse: &self.abuse,
            domains: OURS,
            private,
        }
    }

    /// A project of `team`, with a ready build of each of `branches` (newest last); the first is production.
    fn project(&self, id: &str, team: &str, name: &str, branches: &[&str]) -> ProjectId {
        let project = ProjectId::parse(id).unwrap();
        block_on(self.projects.create(Project {
            id: project.clone(),
            team: TeamId::parse(team).unwrap(),
            name: ProjectSlug::parse(name).unwrap(),
            repo: RepoRef::parse(&format!("acme/{name}")).unwrap(),
            root: None,
            access: AccessPolicy::default(),
            freeze: weft_domain::FreezePolicy::default(),
            firewall: weft_domain::Firewall::default(),
            production_branch: "main".to_owned(),
            imported_from: None,
            build: Default::default(),
            created_at: Timestamp::from_millis(0),
        }))
        .unwrap();
        for (i, branch) in branches.iter().enumerate() {
            let revision = RevisionId::parse(&format!("rev_{id}_{i}")).unwrap();
            block_on(self.deployments.add_revision(Revision {
                id: revision.clone(),
                project: project.clone(),
                branch: (*branch).to_owned(),
                environment: weft_domain::EnvTarget::for_branch(branch, "main"),
                commit: None,
                status: RevisionStatus::Ready,
                failure: None,
                warnings: Vec::new(),
                running: None,
                smoke: None,
                github: None,
                created_at: Timestamp::from_millis(i as u64),
            }))
            .unwrap();
            if i == 0 {
                let mut alias = ProductionAlias::default();
                alias.promote(&revision, RevisionStatus::Ready, 0).unwrap();
                block_on(self.deployments.save_alias(&project, &alias, 0)).unwrap();
            }
        }
        project
    }

    /// A server of `team` whose agent last called `ago` ms before `NOW`, saying it is at `address`.
    fn server(&self, id: &str, team: &str, address: Option<&str>, ago: u64) {
        let mut report = AgentReport::new("0.1.0", Some(4096));
        report.address = address.map(|a| a.parse().unwrap());
        let (server, team) = (ServerId::parse(id).unwrap(), TeamId::parse(team).unwrap());
        block_on(self.servers.seen(&server, &team, &report, Timestamp::from_millis(NOW.as_millis() - ago)))
            .unwrap();
    }

    fn place(&self, project: &ProjectId, environment: EnvTarget, server: &str) {
        let server = ServerId::parse(server).unwrap();
        let placement =
            Placement { project: project.clone(), environment, server, memory_mb: 256, placed_at: NOW };
        block_on(self.servers.place(placement)).unwrap();
    }

    fn wanted(&self, private: bool) -> Vec<(String, Vec<String>)> {
        let zone = block_on(self.names(private).wanted(NOW)).unwrap();
        zone.into_iter().map(|(name, at)| (name, at.iter().map(ToString::to_string).collect())).collect()
    }
}

fn entry(name: &str, addresses: &[&str]) -> (String, Vec<String>) {
    (name.to_owned(), addresses.iter().map(|a| (*a).to_owned()).collect())
}

/// A build of the production branch is production's, at its preview name too: it points where production runs.
#[test]
fn points_production_and_each_branchs_preview_at_the_server_each_is_placed_on() {
    let world = World::default();
    let shop = world.project("prj_shop", "team_a", "shop", &["main", "feature/login"]);
    world.server("srv_a", "team_a", Some("95.217.0.1"), 0);
    world.server("srv_b", "team_a", Some("2a01:4f8::2"), 0);
    world.place(&shop, EnvTarget::Production, "srv_a");
    world.place(&shop, EnvTarget::Preview, "srv_b");
    assert_eq!(
        world.wanted(false),
        [
            entry("feature-login--shop.weft.page", &["2a01:4f8::2"]),
            entry("main--shop.weft.page", &["95.217.0.1"]),
            entry("shop.weft.app", &["95.217.0.1"]),
        ]
    );
}

#[test]
fn points_an_app_placed_nowhere_at_its_own_teams_online_servers_alone() {
    let world = World::default();
    world.project("prj_shop", "team_a", "shop", &["main"]);
    world.server("srv_up", "team_a", Some("95.217.0.1"), 1_000);
    world.server("srv_gone", "team_a", Some("95.217.0.2"), 120_000);
    world.server("srv_quiet", "team_a", None, 0);
    world.server("srv_theirs", "team_b", Some("95.217.0.9"), 0);
    let up = ["95.217.0.1"];
    assert_eq!(world.wanted(false), [entry("main--shop.weft.page", &up), entry("shop.weft.app", &up)]);
}

#[test]
fn never_points_at_a_retired_server() {
    let world = World::default();
    world.project("prj_shop", "team_a", "shop", &["main"]);
    world.server("srv_a", "team_a", Some("95.217.0.1"), 0);
    world.server("srv_old", "team_a", Some("95.217.0.2"), 0);
    let old = ServerId::parse("srv_old").unwrap();
    assert!(block_on(world.servers.stand(&old, Standing::Active, Standing::Draining, true)).unwrap());
    assert!(block_on(world.servers.retire(&old)).unwrap());
    let kept = ["95.217.0.1"];
    assert_eq!(world.wanted(false), [entry("main--shop.weft.page", &kept), entry("shop.weft.app", &kept)]);
}

#[test]
fn leaves_out_a_private_address_unless_the_operator_allows_it() {
    let world = World::default();
    world.project("prj_shop", "team_a", "shop", &["main"]);
    world.server("srv_a", "team_a", Some("10.0.0.5"), 0);
    assert_eq!(world.wanted(false), []);
    let inside = ["10.0.0.5"];
    assert_eq!(world.wanted(true), [entry("main--shop.weft.page", &inside), entry("shop.weft.app", &inside)]);
}

#[test]
fn publishes_what_is_missing_corrects_what_is_wrong_and_removes_what_is_gone_once() {
    let world = World::default();
    let shop = world.project("prj_shop", "team_a", "shop", &["main"]);
    world.server("srv_a", "team_a", Some("95.217.0.1"), 0);
    world.place(&shop, EnvTarget::Production, "srv_a");
    let at = |a: &str| BTreeSet::from([a.parse::<IpAddr>().unwrap()]);
    block_on(world.dns.publish("shop.weft.app", &at("95.217.0.7"))).unwrap();
    block_on(world.dns.publish("deleted.weft.app", &at("95.217.0.7"))).unwrap();
    let pass = block_on(world.names(false).reconcile(NOW)).unwrap();
    let said: Vec<(&str, bool)> = pass.changed.iter().map(|c| (c.name.as_str(), c.removes())).collect();
    // Production is placed on srv_a; the preview of main is placed nowhere, so it points at srv_a too.
    assert_eq!(said, [("deleted.weft.app", true), ("main--shop.weft.page", false), ("shop.weft.app", false)]);
    assert_eq!(world.dns.addresses("shop.weft.app"), [at("95.217.0.1").pop_first().unwrap()]);
    assert!(world.dns.addresses("deleted.weft.app").is_empty());
    assert_eq!(
        block_on(world.names(false).reconcile(NOW)).unwrap(),
        Pass::default(),
        "nothing left to change"
    );
}

#[test]
fn a_pass_that_cannot_publish_says_so_and_the_next_one_finishes() {
    let world = World::default();
    world.project("prj_shop", "team_a", "shop", &["main"]);
    world.server("srv_a", "team_a", Some("95.217.0.1"), 0);
    world.dns.fail(true);
    assert!(matches!(block_on(world.names(false).reconcile(NOW)), Err(NamesError::Dns(_))));
    world.dns.fail(false);
    assert_eq!(
        block_on(world.names(false).reconcile(NOW)).unwrap().changed.len(),
        2,
        "production and main's preview"
    );
    assert_eq!(world.dns.addresses("shop.weft.app"), ["95.217.0.1".parse::<IpAddr>().unwrap()]);
}

#[test]
fn a_name_the_publisher_refuses_holds_back_no_other_and_is_tried_again() {
    let world = World::default();
    world.project("prj_api", "team_a", "api", &["main"]);
    world.project("prj_shop", "team_a", "shop", &["main"]);
    world.server("srv_a", "team_a", Some("95.217.0.1"), 0);
    // The first name in order is one its owner holds at the provider.
    world.dns.refuse("api.weft.app");
    let pass = block_on(world.names(false).reconcile(NOW)).unwrap();
    let changed: Vec<&str> = pass.changed.iter().map(|c| c.name.as_str()).collect();
    assert_eq!(changed, ["main--api.weft.page", "main--shop.weft.page", "shop.weft.app"]);
    let refused: Vec<&str> = pass.refused.iter().map(|(c, _)| c.name.as_str()).collect();
    assert_eq!(refused, ["api.weft.app"]);
    assert!(matches!(pass.refused[0].1, DnsError::Refused(_)));
    assert_eq!(world.dns.addresses("shop.weft.app"), ["95.217.0.1".parse::<IpAddr>().unwrap()]);
    let again = block_on(world.names(false).reconcile(NOW)).unwrap();
    assert_eq!(again.refused.len(), 1, "the next pass tries the refused name again");
}

/// Once a pass has published where a moved app runs, its move records that its names point there (decision 0071).
#[test]
fn a_pass_records_that_a_moved_apps_names_point_at_its_new_server() {
    let world = World::default();
    let shop = world.project("prj_shop", "team_a", "shop", &["main"]);
    world.server("srv_a", "team_a", Some("95.217.0.1"), 0);
    world.server("srv_b", "team_a", Some("95.217.0.2"), 0);
    world.place(&shop, EnvTarget::Production, "srv_a");
    let id = MoveId::parse("mov_1").unwrap();
    let booking = weft_domain::Move {
        id: id.clone(),
        team: TeamId::parse("team_a").unwrap(),
        project: shop,
        environment: EnvTarget::Production,
        from: ServerId::parse("srv_a").unwrap(),
        to: ServerId::parse("srv_b").unwrap(),
        memory_mb: 256,
        phase: MovePhase::Booked,
        cause: weft_domain::MoveCause::Drain,
        booked_at: NOW,
        changed_at: NOW,
        names_at: None,
        why: None,
    };
    assert!(block_on(world.servers.book(booking)).unwrap());
    let names_at = || block_on(world.servers.find_move(&id)).unwrap().unwrap().names_at;
    block_on(world.names(false).reconcile(NOW)).unwrap();
    assert_eq!(names_at(), None, "booked: the app still runs on srv_a");
    for event in [weft_domain::MoveEvent::Stage, weft_domain::MoveEvent::Switch] {
        assert!(block_on(world.servers.advance(&id, event, NOW, None)).unwrap());
    }
    let later = Timestamp::from_millis(NOW.as_millis() + 30_000);
    block_on(world.names(false).reconcile(later)).unwrap();
    assert_eq!(world.dns.addresses("shop.weft.app"), ["95.217.0.2".parse::<IpAddr>().unwrap()]);
    assert_eq!(names_at(), Some(later));
    block_on(world.names(false).reconcile(Timestamp::from_millis(NOW.as_millis() + 60_000))).unwrap();
    assert_eq!(names_at(), Some(later), "the first time is kept");
}

/// A team's edge on its two servers: `srv_a` holding 95.217.0.50, `srv_b` standing by.
fn edge_on(servers: &MemoryServers) -> weft_domain::EdgeRecord {
    use weft_ports::{EdgeStore, EdgeWritten};
    let record = weft_domain::EdgeRecord {
        team: TeamId::parse("team_a").unwrap(),
        cloud: weft_domain::CloudKind::Hetzner,
        address_id: "ip-1".into(),
        address: "95.217.0.50".parse().unwrap(),
        holder: Some(ServerId::parse("srv_a").unwrap()),
        standby: Some(ServerId::parse("srv_b").unwrap()),
        revision: 0,
        since: NOW,
        ending: None,
    };
    let EdgeWritten::Done(started) = block_on(servers.start_edge(&record)).unwrap() else {
        panic!("not started")
    };
    started
}

#[test]
fn points_every_name_of_a_team_with_edge_mode_on_at_its_edge_address_until_it_is_turned_off() {
    use weft_ports::EdgeStore;
    let world = World::default();
    let shop = world.project("prj_shop", "team_a", "shop", &["main", "feature/login"]);
    world.project("prj_blog", "team_b", "blog", &["main"]);
    world.server("srv_a", "team_a", Some("95.217.0.1"), 0);
    world.server("srv_b", "team_a", Some("95.217.0.2"), 0);
    world.server("srv_c", "team_b", Some("95.217.0.3"), 0);
    world.place(&shop, EnvTarget::Production, "srv_b");
    let started = edge_on(&world.servers);
    let edge = ["95.217.0.50"];
    let theirs = ["95.217.0.3"];
    assert_eq!(
        world.wanted(false),
        [
            entry("blog.weft.app", &theirs),
            entry("feature-login--shop.weft.page", &edge),
            entry("main--blog.weft.page", &theirs),
            entry("main--shop.weft.page", &edge),
            entry("shop.weft.app", &edge),
        ],
        "another team's names are its own"
    );
    block_on(world.servers.end_edge(&started.team, started.revision, NOW)).unwrap();
    let wanted = world.wanted(false);
    assert!(wanted.contains(&entry("shop.weft.app", &["95.217.0.2"])), "{wanted:?}");
}

#[test]
fn points_names_back_at_their_servers_while_no_server_can_hold_the_edge_address() {
    use weft_ports::EdgeStore;
    let world = World::default();
    let shop = world.project("prj_shop", "team_a", "shop", &["main"]);
    world.server("srv_a", "team_a", Some("95.217.0.1"), 0);
    world.server("srv_b", "team_a", Some("95.217.0.2"), 0);
    world.place(&shop, EnvTarget::Production, "srv_b");
    let started = edge_on(&world.servers);
    block_on(world.servers.choose_edge(&started.team, started.revision, None, None)).unwrap();
    let wanted = world.wanted(false);
    assert!(wanted.contains(&entry("shop.weft.app", &["95.217.0.2"])), "routed nowhere: {wanted:?}");
    let back = block_on(world.servers.edge(&started.team)).unwrap().unwrap();
    let a = ServerId::parse("srv_a").unwrap();
    block_on(world.servers.choose_edge(&back.team, back.revision, Some(&a), None)).unwrap();
    assert!(world.wanted(false).contains(&entry("shop.weft.app", &["95.217.0.50"])), "held again");
}

/// A project taken down has no name in the zone, on our domains, production or preview, until it is put back.
#[test]
fn leaves_out_every_name_of_a_project_taken_down_until_it_is_put_back() {
    use weft_domain::abuse::{Takedown, TakenDownBy};
    use weft_ports::AbuseStore;
    let world = World::default();
    let shop = world.project("prj_shop", "team_a", "shop", &["main", "fix"]);
    world.project("prj_blog", "team_a", "blog", &["main"]);
    world.server("srv_a", "team_a", Some("95.217.0.1"), 0);
    let at = ["95.217.0.1"];
    let takedown =
        Takedown { project: shop.clone(), by: TakenDownBy::Operator, reason: "Phishing".into(), at: NOW };
    block_on(world.abuse.take_down(&takedown)).unwrap();
    assert_eq!(world.wanted(false), [entry("blog.weft.app", &at), entry("main--blog.weft.page", &at)]);
    assert!(block_on(world.abuse.restore(&shop)).unwrap());
    assert_eq!(world.wanted(false).len(), 5, "shop's three names are back: {:?}", world.wanted(false));
}

/// A private project has no name in the zone (decision 0167): only the projects in its networks reach it, at
/// `<name>.internal`, and no visitor is sent its way. Made public again, its names are back.
#[test]
fn leaves_out_every_name_of_a_private_project_until_it_is_public_again() {
    let world = World::default();
    let api = world.project("prj_api", "team_a", "api", &["main", "fix"]);
    world.project("prj_web", "team_a", "web", &["main"]);
    world.server("srv_a", "team_a", Some("95.217.0.1"), 0);
    let at = ["95.217.0.1"];
    let private = AccessPolicy { private: true, ..AccessPolicy::default() };
    block_on(world.projects.set_access(&api, &private)).unwrap();
    assert_eq!(world.wanted(false), [entry("main--web.weft.page", &at), entry("web.weft.app", &at)]);
    block_on(world.projects.set_access(&api, &AccessPolicy::default())).unwrap();
    assert_eq!(world.wanted(false).len(), 5, "api's three names are back: {:?}", world.wanted(false));
}

#[path = "names_spreads_tests.rs"]
mod spreads;
