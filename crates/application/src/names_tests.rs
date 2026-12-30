use weft_adapter_fakes::{MemoryAbuse, MemoryDeployments, MemoryDns, MemoryProjects, MemoryServers};
use weft_domain::{
    AccessPolicy, AgentReport, BranchLabel, MoveId, MovePhase, ProductionAlias, Project, ProjectSlug,
    RepoRef, Revision, RevisionId, RevisionStatus, preview_host, production_host, project_scope,
};
use weft_testkit::block_on;

use super::*;

const OURS: OurDomains<'static> = OurDomains { platform: "weft.app", previews: "weft.page" };
const NOW: Timestamp = Timestamp::from_millis(600_000);

fn id(text: &str) -> ProjectId {
    ProjectId::parse(text).unwrap()
}

fn slug(name: &str) -> ProjectSlug {
    ProjectSlug::parse(name).unwrap()
}

/// Production host for `name` of `project_id` on our platform domain.
fn prod(project_id: &str, name: &str) -> String {
    production_host(&slug(name), &project_scope(&id(project_id)), OURS.platform)
}

/// Preview host for `branch` of `name` / `project_id` on our previews domain.
fn prev(project_id: &str, branch: &str, name: &str) -> String {
    preview_host(
        &BranchLabel::from_branch(branch),
        &slug(name),
        &project_scope(&id(project_id)),
        OURS.previews,
    )
}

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
            entry(&prev("prj_shop", "feature/login", "shop"), &["2a01:4f8::2"]),
            entry(&prev("prj_shop", "main", "shop"), &["95.217.0.1"]),
            entry(&prod("prj_shop", "shop"), &["95.217.0.1"]),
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
    assert_eq!(
        world.wanted(false),
        [entry(&prev("prj_shop", "main", "shop"), &up), entry(&prod("prj_shop", "shop"), &up)]
    );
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
    assert_eq!(
        world.wanted(false),
        [entry(&prev("prj_shop", "main", "shop"), &kept), entry(&prod("prj_shop", "shop"), &kept)]
    );
}

#[test]
fn leaves_out_a_private_address_unless_the_operator_allows_it() {
    let world = World::default();
    world.project("prj_shop", "team_a", "shop", &["main"]);
    world.server("srv_a", "team_a", Some("10.0.0.5"), 0);
    assert_eq!(world.wanted(false), []);
    let inside = ["10.0.0.5"];
    assert_eq!(
        world.wanted(true),
        [entry(&prev("prj_shop", "main", "shop"), &inside), entry(&prod("prj_shop", "shop"), &inside)]
    );
}

#[test]
fn publishes_what_is_missing_corrects_what_is_wrong_and_removes_what_is_gone_once() {
    let world = World::default();
    let shop = world.project("prj_shop", "team_a", "shop", &["main"]);
    world.server("srv_a", "team_a", Some("95.217.0.1"), 0);
    world.place(&shop, EnvTarget::Production, "srv_a");
    let at = |a: &str| BTreeSet::from([a.parse::<IpAddr>().unwrap()]);
    let shop_host = prod("prj_shop", "shop");
    let main_preview = prev("prj_shop", "main", "shop");
    block_on(world.dns.publish(&shop_host, &at("95.217.0.7"))).unwrap();
    block_on(world.dns.publish("deleted.weft.app", &at("95.217.0.7"))).unwrap();
    let pass = block_on(world.names(false).reconcile(NOW)).unwrap();
    let said: Vec<(&str, bool)> = pass.changed.iter().map(|c| (c.name.as_str(), c.removes())).collect();
    // Production is placed on srv_a; the preview of main is placed nowhere, so it points at srv_a too.
    assert_eq!(
        said,
        [("deleted.weft.app", true), (main_preview.as_str(), false), (shop_host.as_str(), false)]
    );
    assert_eq!(world.dns.addresses(&shop_host), [at("95.217.0.1").pop_first().unwrap()]);
    assert!(world.dns.addresses("deleted.weft.app").is_empty());
    let again = block_on(world.names(false).reconcile(NOW)).unwrap();
    assert_eq!((again.changed, again.refused), (Vec::new(), Vec::new()), "nothing left to change");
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
    assert_eq!(world.dns.addresses(&prod("prj_shop", "shop")), ["95.217.0.1".parse::<IpAddr>().unwrap()]);
}

#[test]
fn a_name_the_publisher_refuses_holds_back_no_other_and_is_tried_again() {
    let world = World::default();
    world.project("prj_api", "team_a", "api", &["main"]);
    world.project("prj_shop", "team_a", "shop", &["main"]);
    world.server("srv_a", "team_a", Some("95.217.0.1"), 0);
    // The first name in order is one its owner holds at the provider.
    let api_host = prod("prj_api", "api");
    let api_preview = prev("prj_api", "main", "api");
    let shop_preview = prev("prj_shop", "main", "shop");
    let shop_host = prod("prj_shop", "shop");
    world.dns.refuse(&api_host);
    let pass = block_on(world.names(false).reconcile(NOW)).unwrap();
    let changed: Vec<&str> = pass.changed.iter().map(|c| c.name.as_str()).collect();
    assert_eq!(changed, [api_preview.as_str(), shop_preview.as_str(), shop_host.as_str()]);
    let refused: Vec<&str> = pass.refused.iter().map(|(c, _)| c.name.as_str()).collect();
    assert_eq!(refused, [api_host.as_str()]);
    assert!(matches!(pass.refused[0].1, DnsError::Refused(_)));
    assert_eq!(world.dns.addresses(&shop_host), ["95.217.0.1".parse::<IpAddr>().unwrap()]);
    let again = block_on(world.names(false).reconcile(NOW)).unwrap();
    assert_eq!(again.refused.len(), 1, "the next pass tries the refused name again");
}

/// Once a pass has published where a moved app's visitors are led, its move records that its names point there (decision 0071).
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
        memory_mb: 512,
        phase: MovePhase::Booked,
        cause: weft_domain::MoveCause::Drain,
        booked_at: NOW,
        changed_at: NOW,
        names_at: None,
        led_at: None,
        why: None,
    };
    assert!(block_on(world.servers.book(booking)).unwrap());
    let names_at = || block_on(world.servers.find_move(&id)).unwrap().unwrap().names_at;
    block_on(world.names(false).reconcile(NOW)).unwrap();
    assert_eq!(names_at(), None, "booked: the app still runs on srv_a");
    for event in [weft_domain::MoveEvent::Stage, weft_domain::MoveEvent::Switch] {
        assert!(block_on(world.servers.advance(&id, event, NOW, None)).unwrap());
    }
    block_on(world.names(false).reconcile(NOW)).unwrap();
    assert_eq!(names_at(), None, "switched: its visitors are led to srv_a until srv_b has its certificates");
    assert!(block_on(world.servers.lead(&id, NOW)).unwrap());
    let later = Timestamp::from_millis(NOW.as_millis() + 30_000);
    block_on(world.names(false).reconcile(later)).unwrap();
    assert_eq!(world.dns.addresses(&prod("prj_shop", "shop")), ["95.217.0.2".parse::<IpAddr>().unwrap()]);
    assert_eq!(names_at(), Some(later));
    block_on(world.names(false).reconcile(Timestamp::from_millis(NOW.as_millis() + 60_000))).unwrap();
    assert_eq!(names_at(), Some(later), "the first time is kept");
}

#[path = "names_access_tests.rs"]
mod access;

#[path = "names_edge_tests.rs"]
mod edge;

#[path = "names_moves_tests.rs"]
mod moves;

#[path = "names_spreads_tests.rs"]
mod spreads;

#[path = "names_passes_tests.rs"]
mod passes;

#[path = "names_recorded_tests.rs"]
mod recorded;

#[path = "names_held_tests.rs"]
mod held;
