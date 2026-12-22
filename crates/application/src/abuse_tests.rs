use weft_adapter_fakes::{
    ManualClock, MemoryAbuse, MemoryActivity, MemoryDomains, MemoryProjects, SequentialIds,
};
use weft_domain::{AccessPolicy, CustomDomain, RepoRef, Timestamp, project_scope};
use weft_ports::ActivityStore;
use weft_testkit::block_on;

use super::*;

const OURS: OurDomains<'static> = OurDomains { platform: "weft.app", previews: "weft.page" };

#[derive(Default)]
struct World {
    store: MemoryAbuse,
    projects: MemoryProjects,
    domains: MemoryDomains,
    activity: MemoryActivity,
    clock: ManualClock,
    ids: SequentialIds,
}

type Uses<'a> =
    Abuse<'a, MemoryAbuse, MemoryProjects, MemoryDomains, MemoryActivity, ManualClock, SequentialIds>;

impl World {
    fn abuse(&self) -> Uses<'_> {
        Abuse {
            store: &self.store,
            projects: &self.projects,
            domains: &self.domains,
            activity: &self.activity,
            clock: &self.clock,
            ids: &self.ids,
            ours: OURS,
        }
    }

    fn project(&self, id: &str, team: &str, name: &str) -> Project {
        let project = Project {
            id: ProjectId::parse(id).unwrap(),
            team: TeamId::parse(team).unwrap(),
            name: ProjectSlug::parse(name).unwrap(),
            repo: RepoRef::parse(&format!("acme/{name}")).unwrap(),
            root: None,
            access: AccessPolicy::default(),
            freeze: weft_domain::FreezePolicy::default(),
            firewall: weft_domain::Firewall::default(),
            production_branch: "main".to_owned(),
            branch_previews_enabled: true,
            auto_deploy: true,
            worker_only: false,
            uptime_alerts_enabled: true,
            uptime_recovery_alerts: true,
            downtime_alert_delay_seconds: None,
            pause_alerts_during_deploy: None,
            imported_from: None,
            build: Default::default(),
            created_at: Timestamp::from_millis(0),
        };
        block_on(self.projects.create(project.clone())).unwrap();
        project
    }

    fn report(&self, address: &str, reason: &str) -> Result<Option<Report>, AbuseError> {
        let raw = RawReport { address, reason, details: "A copy of my bank's page", contact: None };
        block_on(self.abuse().report(raw))
    }
}

#[test]
fn takes_a_report_about_an_app_on_our_domains_or_a_custom_domain() {
    let world = World::default();
    let shop = world.project("prj_shop", "team_a", "shop");
    let scope = project_scope(&shop.id);
    block_on(
        world
            .domains
            .add(&shop.id, &CustomDomain::parse("shop.example.com", &["weft.app", "weft.page"]).unwrap()),
    )
    .unwrap();
    let production = format!("https://shop-{scope}.weft.app/login");
    let preview = format!("fix--shop-{scope}.weft.page");
    for address in [production.as_str(), preview.as_str(), "http://Shop.Example.com/pay"] {
        let report = world.report(address, "phishing").unwrap().unwrap();
        assert_eq!((report.project.as_str(), report.team.as_str()), ("prj_shop", "team_a"), "{address}");
    }
    let overview = block_on(world.abuse().overview()).unwrap();
    assert_eq!(overview.reports.len(), 1, "one project, one reason: one report");
    assert_eq!(overview.reports[0].report.times, 3);
    assert_eq!(overview.reports[0].project.as_str(), "shop");
}

#[test]
fn refuses_a_report_about_what_it_does_not_serve_or_gives_no_reason() {
    let world = World::default();
    let shop = world.project("prj_shop", "team_a", "shop");
    let shop_url = format!("https://shop-{}.weft.app/", project_scope(&shop.id));
    assert_eq!(world.report("https://example.com/login", "phishing"), Err(ReportError::NotServed.into()));
    assert_eq!(world.report("https://nobody.weft.app/", "phishing"), Err(ReportError::NotServed.into()));
    assert_eq!(world.report(&shop_url, "scam"), Err(ReportError::NoReason.into()));
    assert_eq!(world.report("javascript:alert(1)", "phishing"), Err(ReportError::NotAnAddress.into()));
    assert!(block_on(world.abuse().overview()).unwrap().reports.is_empty());
}

#[test]
fn a_takedown_closes_reports_logs_it_to_the_team_and_answers_later_reports_without_keeping_them() {
    let world = World::default();
    let shop = world.project("prj_shop", "team_a", "shop");
    let shop_url = format!("https://shop-{}.weft.app/", project_scope(&shop.id));
    world.report(&shop_url, "phishing").unwrap();
    let taken = block_on(world.abuse().take_down("shop", " Phishing for a bank's customers ")).unwrap();
    assert_eq!((taken.project.as_str(), taken.team.as_str()), ("shop", "team_a"));
    let takedown = taken.takedown;
    assert_eq!(
        takedown.said(),
        "taken down by this control plane's operator: Phishing for a bank's customers"
    );
    let overview = block_on(world.abuse().overview()).unwrap();
    assert!(overview.reports.is_empty());
    assert_eq!(overview.taken_down.len(), 1);
    assert_eq!(
        (overview.taken_down[0].project.as_str(), overview.taken_down[0].team.as_str()),
        ("shop", "team_a")
    );
    assert_eq!(world.report(&shop_url, "phishing"), Ok(None), "answered, and kept nowhere");
    assert!(block_on(world.abuse().overview()).unwrap().reports.is_empty());
    let logged = block_on(world.activity.recent(&TeamId::parse("team_a").unwrap(), 10)).unwrap();
    assert_eq!(logged[0].what, "took shop down");
    assert_eq!(logged[0].why, takedown.said());
    assert_eq!(logged[0].by, OPERATOR);
}

#[test]
fn says_why_a_deploy_of_a_project_taken_down_is_refused_until_it_is_put_back() {
    let world = World::default();
    let shop = world.project("prj_shop", "team_a", "shop");
    assert_eq!(block_on(takedown_refusal(&world.store, &shop)), Ok(None));
    block_on(world.abuse().take_down("shop", "Phishing")).unwrap();
    let refusal = block_on(takedown_refusal(&world.store, &shop)).unwrap().unwrap();
    assert!(
        refusal.starts_with("shop was taken down by this control plane's operator: Phishing."),
        "{refusal}"
    );
    assert_eq!(block_on(world.abuse().restore("shop")).unwrap().id, shop.id);
    assert_eq!(block_on(takedown_refusal(&world.store, &shop)), Ok(None));
    let logged = block_on(world.activity.recent(&shop.team, 10)).unwrap();
    assert_eq!(logged[0].what, "put shop back");
}

/// Taken down first and told after, a store that failed between the two left an app off the web and nothing in its team's
/// activity to say when, by whom or why.
#[test]
fn takes_nothing_down_that_it_cannot_tell_of_and_asked_again_does_both() {
    let world = World::default();
    let shop = world.project("prj_shop", "team_a", "shop");
    let shop_url = format!("https://shop-{}.weft.app/", project_scope(&shop.id));
    world.report(&shop_url, "phishing").unwrap();
    world.activity.fail_next_word();
    let failed = block_on(world.abuse().take_down("shop", "Phishing")).unwrap_err();
    assert!(matches!(failed, AbuseError::Unavailable(_)), "{failed:?}");
    assert_eq!(block_on(takedown_refusal(&world.store, &shop)), Ok(None), "still up");
    assert_eq!(block_on(world.abuse().overview()).unwrap().reports.len(), 1, "its report is still open");
    block_on(world.abuse().take_down("shop", "Phishing")).unwrap();
    assert!(block_on(takedown_refusal(&world.store, &shop)).unwrap().is_some());
    let logged = block_on(world.activity.recent(&shop.team, 10)).unwrap();
    let said: Vec<_> = logged.iter().map(|entry| entry.what.as_str()).collect();
    assert_eq!(said, ["took shop down"], "told once");
}

/// Put back first and told after, asking again found nothing to put back, and its team was never told.
#[test]
fn puts_a_project_back_and_tells_of_it_when_asked_again_after_it_could_not_tell() {
    let world = World::default();
    let shop = world.project("prj_shop", "team_a", "shop");
    block_on(world.abuse().take_down("shop", "Phishing")).unwrap();
    world.activity.fail_next_word();
    let failed = block_on(world.abuse().restore("shop")).unwrap_err();
    assert!(matches!(failed, AbuseError::Unavailable(_)), "{failed:?}");
    assert!(block_on(takedown_refusal(&world.store, &shop)).unwrap().is_some(), "still down");
    block_on(world.abuse().restore("shop")).unwrap();
    let logged = block_on(world.activity.recent(&shop.team, 10)).unwrap();
    let said: Vec<_> = logged.iter().map(|entry| entry.what.as_str()).collect();
    assert_eq!(said, ["put shop back", "took shop down"]);
}

#[test]
fn names_what_it_cannot_find_or_change() {
    let world = World::default();
    let shop = world.project("prj_shop", "team_a", "shop");
    assert_eq!(
        block_on(world.abuse().take_down("nope", "Phishing")),
        Err(AbuseError::NoProject("nope".into()))
    );
    assert_eq!(block_on(world.abuse().take_down("shop", "  ")), Err(TakedownError::NoReason.into()));
    assert_eq!(block_on(world.abuse().restore("shop")), Err(AbuseError::NotDown("shop".into())));
    assert_eq!(block_on(world.abuse().dismiss("abr_9")), Err(AbuseError::NoReport("abr_9".into())));
    let shop_url = format!("https://shop-{}.weft.app/", project_scope(&shop.id));
    let report = world.report(&shop_url, "spam").unwrap().unwrap();
    assert_eq!(block_on(world.abuse().dismiss(&report.id)), Ok(()));
    assert!(block_on(world.abuse().overview()).unwrap().reports.is_empty());
}

/// Two teams may both have a `shop` (decision 0195), and a phishing app may copy an honest one's name.
#[test]
fn takes_down_the_project_meant_and_never_another_teams_of_the_same_name() {
    let world = World::default();
    let honest = world.project("prj_honest01", "team_a", "shop");
    let phishing = world.project("prj_phishing", "team_b", "shop");
    block_on(world.domains.add(&phishing.id, &CustomDomain::parse("bank.example", &[]).unwrap())).unwrap();
    let refused = block_on(world.abuse().take_down("shop", "Phishing")).unwrap_err();
    assert_eq!(refused.to_string(), "2 teams have a shop: say whose, as team_a/shop or team_b/shop");
    assert!(
        block_on(world.abuse().overview()).unwrap().taken_down.is_empty(),
        "neither, until it is said whose"
    );
    let address = format!("https://shop-{}.weft.app/login", project_scope(&phishing.id));
    for said in [address.as_str(), "https://bank.example/pay?now=1", "team_b/shop", " prj_phishing "] {
        let taken = block_on(world.abuse().take_down(said, "Phishing")).unwrap();
        assert_eq!((&taken.takedown.project, taken.team.as_str()), (&phishing.id, "team_b"), "{said}");
        assert_eq!(block_on(world.abuse().restore(said)).unwrap().id, phishing.id, "{said}");
    }
    assert_eq!(block_on(takedown_refusal(&world.store, &honest)), Ok(None));
    for nobodys in ["team_c/shop", "prj_nobody", "shop-00000000.weft.app", "bank.example.org", "prj_"] {
        let refused = block_on(world.abuse().take_down(nobodys, "Phishing"));
        assert_eq!(refused, Err(AbuseError::NoProject(nobodys.to_owned())));
    }
}
