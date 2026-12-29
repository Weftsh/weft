use std::cell::RefCell;
use std::collections::BTreeMap;
use std::time::Duration;

use proptest::prelude::*;
use weft_adapter_fakes::{MemoryDeployments, MemoryDomains, MemoryServers};
use weft_domain::{
    AgentReport, CustomDomain, Placement, ProductionAlias, Revision, RevisionStatus, SaidTls, ServerApp,
    ServerId, TeamId, Timestamp, failover,
};
use weft_testkit::block_on;
use weft_testkit::deployment_store::revision;
use weft_testkit::project_store::project;

use super::*;

const NOW: Timestamp = Timestamp::from_millis(600_000);
/// shop's custom domains, its own name, and the preview name of its production's branch.
const DOMAINS: [&str; 2] = ["shop.example.com", "www.shop.example.com"];
const OWN: &str = "shop-shoptzqw.weft.test";
const BRANCH: &str = "main--shop-shoptzqw.preview.test";
const RUNNING: &[(&str, &str, Awake)] = &[("shop", "rev_2", Awake::Running)];

#[derive(Default)]
struct World {
    servers: MemoryServers,
    deployments: MemoryDeployments,
    domains: MemoryDomains,
    /// What each server said last.
    words: RefCell<BTreeMap<String, ServerApps>>,
}

fn id(text: &str) -> ProjectId {
    ProjectId::parse(text).unwrap()
}

fn server(text: &str) -> ServerId {
    ServerId::parse(text).unwrap()
}

/// `host`, served with a certificate that outlasts every test here.
fn active(host: &str) -> SaidTls {
    let not_after = Some(u64::MAX);
    SaidTls { host: host.to_owned(), state: "active".to_owned(), not_after, ..SaidTls::default() }
}

fn refused(host: &str) -> SaidTls {
    let (state, detail) = ("refused".to_owned(), Some("too many orders".to_owned()));
    SaidTls { host: host.to_owned(), state, detail, failures: Some(3), ..SaidTls::default() }
}

impl World {
    /// `project`'s production placed on srv_a, live at `current`, and spread to srv_b.
    fn spread(&self, project: &str, current: &str) {
        let team = TeamId::first();
        for on in ["srv_a", "srv_b"] {
            let report = AgentReport::new("0.1.0", Some(4096));
            block_on(self.servers.seen(&server(on), &team, &report, NOW)).unwrap();
        }
        let home = Placement {
            project: id(project),
            environment: EnvTarget::Production,
            server: server("srv_a"),
            memory_mb: 512,
            placed_at: NOW,
        };
        block_on(self.servers.place(home)).unwrap();
        let mut alias = ProductionAlias::default();
        alias.promote(&RevisionId::parse(current).unwrap(), RevisionStatus::Ready, 0).unwrap();
        block_on(self.deployments.save_alias(&id(project), &alias, 0)).unwrap();
        let made = Spread {
            team,
            project: id(project),
            server: server("srv_b"),
            memory_mb: 512,
            phase: SpreadPhase::Starting,
            made_at: NOW,
            left_at: None,
        };
        assert!(block_on(self.servers.spread(made, failover::cutoff(NOW))).unwrap());
    }

    /// `on` says this of its apps, and that it can get a certificate for each.
    fn said(&self, on: &str, apps: &[(&str, &str, Awake)]) -> Vec<ProjectId> {
        self.says(on, NOW, apps, vec![], true)
    }

    fn says(
        &self,
        on: &str,
        at: Timestamp,
        apps: &[(&str, &str, Awake)],
        tls: Vec<SaidTls>,
        answers_sent_on: bool,
    ) -> Vec<ProjectId> {
        self.tries(on, at, apps, tls, answers_sent_on).unwrap()
    }

    fn tries(
        &self,
        on: &str,
        at: Timestamp,
        apps: &[(&str, &str, Awake)],
        tls: Vec<SaidTls>,
        answers_sent_on: bool,
    ) -> Result<Vec<ProjectId>, ServedError> {
        let apps = apps
            .iter()
            .map(|(project, revision, awake)| ServerApp {
                project: id(project),
                revision: (*revision).to_owned(),
                awake: *awake,
                last_visit: None,
                freeze_after: None,
                stands_in_for: None,
                over_memory: None,
            })
            .collect();
        let word = ServerApps { server: server(on), at, apps, tls: ServerTls::held(tls) };
        self.words.borrow_mut().insert(on.to_owned(), word.clone());
        let spreads = SpreadsServed {
            servers: &self.servers,
            deployments: &self.deployments,
            domains: &self.domains,
            ours: OurDomains { platform: "weft.test", previews: "preview.test" },
        };
        let team = block_on(self.servers.list(&TeamId::first())).unwrap();
        let mut words: Vec<_> = self.words.borrow().values().cloned().collect();
        words.retain(|w| team.iter().any(|s| s.id == w.server && !failover::quiet(s, at)));
        words.retain(|w| at.since(w.at) <= Duration::from_secs(3 * 60));
        let projects = ["shop", "blog"].map(|name| project(name, "team_1", name));
        let said = Said { word: &word, answers_sent_on, projects: &projects, words: &words };
        let starting = block_on(spreads.starting(&word)).unwrap();
        block_on(spreads.said(said, &starting))
    }

    /// shop's production, live at rev_2 on srv_a and starting on srv_b, answers on `DOMAINS`, `OWN` and `BRANCH`.
    fn certified() -> Self {
        let world = Self::default();
        world.spread("shop", "rev_2");
        for domain in DOMAINS {
            let domain = CustomDomain::parse(domain, &[]).unwrap();
            block_on(world.domains.add(&id("shop"), &domain)).unwrap();
        }
        world.built("rev_2", EnvTarget::Production, "main", 2);
        world
    }

    fn built(&self, id: &str, environment: EnvTarget, branch: &str, at: u64) {
        let made = revision(id, "shop", RevisionStatus::Ready, at);
        let made = Revision { environment, branch: branch.to_owned(), ..made };
        block_on(self.deployments.add_revision(made)).unwrap();
    }

    /// The home says that it has a certificate for each of `names`.
    fn home_has(&self, names: &[&str]) {
        self.says("srv_a", NOW, RUNNING, names.iter().map(|name| active(name)).collect(), true);
    }

    /// Whether shop serves on srv_b by its word that it runs there and has `tls`.
    fn serves_with(&self, tls: Vec<SaidTls>) -> bool {
        self.says("srv_b", NOW, RUNNING, tls, true) == [id("shop")]
    }

    fn phase(&self, project: &str) -> SpreadPhase {
        let spreads = block_on(self.servers.spreads()).unwrap();
        spreads.into_iter().find(|s| s.project == id(project)).unwrap().phase
    }
}

#[test]
fn a_spread_serves_once_its_server_says_the_productions_current_revision_runs_there() {
    let world = World::default();
    world.spread("shop", "rev_2");
    assert_eq!(world.said("srv_b", &[("shop", "rev_1", Awake::Running)]), [], "an older revision");
    assert_eq!(world.said("srv_b", &[("shop", "rev_2", Awake::Waking)]), [], "still starting");
    assert_eq!(world.said("srv_a", &[("shop", "rev_2", Awake::Running)]), [], "the home's word");
    assert_eq!(world.phase("shop"), SpreadPhase::Starting);
    assert_eq!(world.said("srv_b", &[("shop", "rev_2", Awake::Running)]), [id("shop")]);
    assert_eq!(world.phase("shop"), SpreadPhase::Serving);
    assert_eq!(world.said("srv_b", &[("shop", "rev_2", Awake::Running)]), [], "serving already");
}

#[test]
fn a_word_of_one_app_serves_no_other_apps_spread() {
    let world = World::default();
    world.spread("shop", "rev_2");
    world.spread("blog", "rev_9");
    assert_eq!(world.said("srv_b", &[("blog", "rev_2", Awake::Running)]), []);
    assert_eq!(world.said("srv_b", &[("blog", "rev_9", Awake::Running)]), [id("blog")]);
    assert_eq!((world.phase("shop"), world.phase("blog")), (SpreadPhase::Starting, SpreadPhase::Serving));
}

#[test]
fn a_spread_serves_by_the_word_that_its_server_has_the_last_certificate_that_was_lacking() {
    let world = World::certified();
    let all = [DOMAINS[0], DOMAINS[1], OWN, BRANCH];
    world.home_has(&all);
    assert!(!world.serves_with(vec![]), "srv_b says nothing of a certificate");
    for lacks in all {
        let others = all.into_iter().filter(|name| *name != lacks).map(active);
        assert!(!world.serves_with(others.chain([refused(lacks)]).collect()), "{lacks} is shop's");
    }
    assert_eq!(world.phase("shop"), SpreadPhase::Starting);
    assert!(world.serves_with(all.map(active).to_vec()), "in that same call");
    assert!(!world.serves_with(vec![refused(OWN)]), "it serves already");
    assert_eq!(world.phase("shop"), SpreadPhase::Serving, "and goes on, whatever its server says later");
}

/// A router from before it answered a challenge sent on to it may get no certificate until the spread serves.
#[test]
fn a_server_that_does_not_say_it_answers_challenges_sent_on_is_not_held_up() {
    for (says, tls) in [("nothing", vec![]), ("that it was refused", vec![refused(DOMAINS[0])])] {
        let world = World::certified();
        world.home_has(&DOMAINS);
        assert_eq!(world.says("srv_b", NOW, RUNNING, tls, false), [id("shop")], "it says {says}");
    }
}

#[test]
fn a_home_without_a_certificate_in_force_for_the_app_holds_no_spread_up() {
    let run_out = SaidTls { not_after: Some(NOW.as_millis()), ..active(DOMAINS[0]) };
    for tls in [vec![], vec![refused(DOMAINS[0])], vec![run_out], vec![active("blog.example.com")]] {
        let world = World::certified();
        world.says("srv_a", NOW, RUNNING, tls.clone(), true);
        assert!(world.serves_with(vec![]), "the home says {tls:?}");
    }
    assert!(World::certified().serves_with(vec![]), "the home has said nothing");
}

#[test]
fn a_name_that_dns_leads_to_other_addresses_holds_no_spread_up() {
    let world = World::certified();
    world.home_has(&DOMAINS);
    let elsewhere = SaidTls {
        host: DOMAINS[1].to_owned(),
        state: "waiting_dns".to_owned(),
        observed: vec!["198.51.100.7".to_owned()],
        ..SaidTls::default()
    };
    assert!(world.serves_with(vec![active(DOMAINS[0]), elsewhere]));
}

/// A domain whose record was removed: its home serves the certificate it has until that runs out, and the spread's
/// server finds no address to ask for one at. A lookup that failed says the same, so it is given time to be another.
#[test]
fn a_name_with_no_address_in_dns_holds_a_spread_up_for_two_minutes_and_no_longer() {
    let world = World::certified();
    let nowhere =
        || SaidTls { host: DOMAINS[1].to_owned(), state: "waiting_dns".to_owned(), ..SaidTls::default() };
    let serves_after = |seconds: u64, tls: Vec<SaidTls>| {
        let now = NOW.plus(Duration::from_secs(seconds));
        let (team, report) = (TeamId::first(), AgentReport::new("0.1.0", Some(4096)));
        block_on(world.servers.seen(&server("srv_a"), &team, &report, now)).unwrap();
        world.says("srv_a", now, RUNNING, DOMAINS.map(active).to_vec(), true);
        world.says("srv_b", now, RUNNING, tls, true) == [id("shop")]
    };
    assert!(!serves_after(0, vec![active(DOMAINS[0]), nowhere()]), "the lookup may have failed");
    assert!(!serves_after(119, vec![active(DOMAINS[0]), nowhere()]), "and still may");
    assert!(!serves_after(120, vec![nowhere()]), "visitors reach the other name, which has no certificate");
    assert!(!serves_after(120, vec![active(DOMAINS[0]), refused(DOMAINS[1])]), "it has an address");
    assert!(!serves_after(120, vec![active(DOMAINS[0])]), "nothing is said of it");
    assert!(serves_after(120, vec![active(DOMAINS[0]), nowhere()]));
}

/// The branch's preview name shows a newer build that is not live, and `fix` a preview: no spread answers for either.
#[test]
fn a_name_that_does_not_show_the_live_build_holds_no_spread_up() {
    let world = World::certified();
    world.built("rev_3", EnvTarget::Production, "main", 3);
    world.built("rev_4", EnvTarget::Preview, "fix", 4);
    world.home_has(&[OWN, BRANCH, "fix--shop-shoptzqw.preview.test"]);
    assert!(!world.serves_with(vec![]), "its own name shows the live build");
    assert!(world.serves_with(vec![active(OWN)]));
}

#[test]
fn a_full_word_holds_no_spread_up_for_a_name_it_leaves_out() {
    let others = |count: usize| (0..count).map(|n| active(&format!("a{n:04}.example.com")));
    let world = World::certified();
    world.home_has(&DOMAINS);
    assert!(!world.serves_with(others(MAX_TLS_HOSTS - 1).collect()), "it has room to name them");
    let lacks_one = others(MAX_TLS_HOSTS).chain([refused(DOMAINS[1])]);
    assert!(!world.serves_with(lacks_one.collect()), "it names one it lacks");
    assert!(world.serves_with(others(MAX_TLS_HOSTS).collect()));
}

#[derive(Debug, Clone)]
enum Step {
    /// srv_a's agent says that it has a certificate for each name, or for none.
    HomeSays(bool),
    /// The authority gives srv_b a certificate for one of the names.
    Issued(usize),
    /// srv_b's agent says which it has, and whether the app runs there.
    SpreadSays(bool),
    Passes(u64),
}

proptest! {
    /// `ServesCertified` and `CertifiedServes`: whatever order the two servers' words, the authority's and the home's
    /// silence come in, a spread serves by its server's word that the app runs exactly where that lacks no certificate
    /// that the home, while it is calling, says it has.
    #[test]
    fn a_spread_serves_as_the_model_has_it(steps in proptest::collection::vec(prop_oneof![
        any::<bool>().prop_map(Step::HomeSays),
        (0..DOMAINS.len()).prop_map(Step::Issued),
        any::<bool>().prop_map(Step::SpreadSays),
        (1u64..50).prop_map(Step::Passes),
    ], 0..40)) {
        let world = World::certified();
        let mut now = NOW;
        let mut has = [false; 2];
        let mut home = None;
        for step in steps {
            match step {
                Step::HomeSays(certified) => {
                    block_on(world.servers.seen(&server("srv_a"), &TeamId::first(), &AgentReport::new("0.1.0", Some(4096)), now)).unwrap();
                    let tls = if certified { DOMAINS.map(active).to_vec() } else { vec![] };
                    world.says("srv_a", now, RUNNING, tls, true);
                    home = Some((certified, now));
                }
                Step::Issued(name) => has[name] = true,
                Step::Passes(seconds) => now = now.plus(Duration::from_secs(seconds)),
                Step::SpreadSays(runs) => {
                    let waits = world.phase("shop") == SpreadPhase::Starting;
                    let tls = DOMAINS.iter().zip(has).filter(|(_, has)| *has).map(|(name, _)| active(name));
                    let apps = if runs { RUNNING } else { &[("shop", "rev_2", Awake::Waking)] };
                    let served = world.says("srv_b", now, apps, tls.collect(), true);
                    let calling = home.is_some_and(|(certified, at)| certified && now.since(at) < failover::FAIL_AFTER);
                    prop_assert_eq!(!served.is_empty(), waits && runs && (!calling || has == [true; 2]), "at {:?}", now);
                }
            }
        }
    }
}

/// blog's production, as shop's, is starting on srv_b.
fn two_starting() -> World {
    let world = World::default();
    world.spread("blog", "rev_1");
    world.spread("shop", "rev_2");
    world
}

const BOTH: &[(&str, &str, Awake)] = &[("blog", "rev_1", Awake::Running), ("shop", "rev_2", Awake::Running)];

#[test]
fn one_whose_production_does_not_read_back_waits_and_the_other_serves() {
    let world = two_starting();
    world.deployments.unread_alias(&id("blog"), true);
    assert_eq!(world.said("srv_b", BOTH), [id("shop")]);
    assert_eq!(world.said("srv_b", BOTH), [], "no guess is made of blog");
    world.deployments.unread_alias(&id("blog"), false);
    assert_eq!(world.said("srv_b", BOTH), [id("blog")]);
}

#[test]
fn a_store_that_does_not_answer_fails_the_word_and_makes_none_serve() {
    let world = two_starting();
    world.deployments.fail_reads(true);
    let failed = world.tries("srv_b", NOW, BOTH, vec![], true).unwrap_err().to_string();
    assert!(failed.contains("the connection was lost"), "{failed}");
    world.deployments.fail_reads(false);
    assert_eq!(world.said("srv_b", BOTH).len(), 2);
}
