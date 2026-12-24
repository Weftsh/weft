use super::*;
use weft_contracts::HostRoute;

fn route(revision: &str, environment: RouteEnvironment) -> HostRoute {
    HostRoute {
        host: format!("{revision}.example.test"),
        project: "prj_1".to_owned(),
        revision: revision.to_owned(),
        environment,
        freeze_after_seconds: None,
        moving: None,
        spread_from: None,
        memory_mb: None,
        servers: Vec::new(),
        published: Vec::new(),
    }
}

fn table(routes: Vec<HostRoute>) -> RoutingTable {
    RoutingTable { routes, ..RoutingTable::default() }
}

fn keys(revisions: &[&str]) -> BTreeSet<String> {
    revisions.iter().map(|r| Upstreams::key("prj_1", r)).collect()
}

const PRODUCTION: AppLimits = AppLimits::for_environment(EnvTarget::Production);
const PREVIEW: AppLimits = AppLimits::for_environment(EnvTarget::Preview);

#[test]
fn an_app_nobody_has_said_anything_about_gets_previews_limits() {
    assert_eq!(Held::default().limits(&Upstreams::key("prj_1", "rev_1")), PREVIEW);
}

#[test]
fn a_fresh_production_build_starts_with_productions_limits() {
    let held = Held::default();
    held.launched(Upstreams::key("prj_1", "rev_1"), true);
    assert_eq!(held.limits(&Upstreams::key("prj_1", "rev_1")), PRODUCTION);
}

#[test]
fn a_preview_promoted_to_production_is_raised_once() {
    let held = Held::default();
    let preview = table(vec![route("rev_1", RouteEnvironment::Preview)]);
    assert!(held.follow(&preview, &keys(&["rev_1"])).is_empty());
    let promoted =
        table(vec![route("rev_1", RouteEnvironment::Preview), route("rev_1", RouteEnvironment::Production)]);
    assert_eq!(held.follow(&promoted, &keys(&["rev_1"])), keys(&["rev_1"]));
    assert_eq!(held.limits(&Upstreams::key("prj_1", "rev_1")), PRODUCTION);
    assert!(held.follow(&promoted, &keys(&["rev_1"])).is_empty());
}

#[test]
fn a_revision_that_stops_being_production_starts_next_time_with_previews_limits() {
    let held = Held::default();
    let live = table(vec![route("rev_1", RouteEnvironment::Production)]);
    held.follow(&live, &keys(&["rev_1"]));
    let rolled_back =
        table(vec![route("rev_1", RouteEnvironment::Preview), route("rev_0", RouteEnvironment::Production)]);
    assert_eq!(held.follow(&rolled_back, &keys(&["rev_0", "rev_1"])), keys(&["rev_0"]));
    assert_eq!(held.limits(&Upstreams::key("prj_1", "rev_1")), PREVIEW);
}

#[test]
fn an_app_no_longer_routed_is_forgotten() {
    let held = Held::default();
    held.follow(&table(vec![route("rev_1", RouteEnvironment::Production)]), &keys(&["rev_1"]));
    held.follow(&table(vec![]), &keys(&[]));
    assert_eq!(held.limits(&Upstreams::key("prj_1", "rev_1")), PREVIEW);
}

#[test]
fn the_table_read_at_the_start_says_the_limits_until_the_first_followed_and_never_that_an_app_was_raised() {
    let live = table(vec![route("rev_1", RouteEnvironment::Production)]);
    let key = Upstreams::key("prj_1", "rev_1");
    let held = Held::at_start(&live);
    assert_eq!(held.limits(&key), PRODUCTION);
    assert_eq!(held.limits(&Upstreams::key("prj_1", "rev_2")), PREVIEW);
    assert_eq!(held.follow(&live, &keys(&["rev_1"])), keys(&["rev_1"]), "it may run with a preview's");
    held.follow(&table(vec![]), &keys(&[]));
    assert_eq!(held.limits(&key), PREVIEW, "no longer routed, it is forgotten");
}
