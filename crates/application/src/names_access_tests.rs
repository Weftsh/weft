//! Names left out of the zone for a taken-down or private project, then put back, and those a stopped one keeps.

use weft_domain::abuse::{Takedown, TakenDownBy};
use weft_ports::{AbuseStore, TellsOfTakedowns};

use super::*;

/// A project taken down has no name in the zone, on our domains, production or preview, until it is put back.
#[test]
fn leaves_out_every_name_of_a_project_taken_down_until_it_is_put_back() {
    let world = World::default();
    let shop = world.project("prj_shop", "team_a", "shop", &["main", "fix"]);
    world.project("prj_blog", "team_a", "blog", &["main"]);
    world.server("srv_a", "team_a", Some("95.217.0.1"), 0);
    let at = ["95.217.0.1"];
    let takedown =
        Takedown { project: shop.clone(), by: TakenDownBy::Operator, reason: "Phishing".into(), at: NOW };
    block_on(world.abuse.take_down(&takedown)).unwrap();
    assert_eq!(
        world.wanted(false),
        [entry(&prod("prj_blog", "blog"), &at), entry(&prev("prj_blog", "main", "blog"), &at)]
    );
    let (log, back) =
        (weft_adapter_fakes::MemoryActivity::default(), weft_testkit::tells_of_servers::word(1, "put back"));
    assert!(block_on(world.abuse.restore(&log, &shop, &back)).unwrap());
    assert_eq!(world.wanted(false).len(), 5, "shop's three names are back: {:?}", world.wanted(false));
}

/// Its team means to come back (decision 1829): its visitors are told that it is stopped, at every name it has.
#[test]
fn a_stopped_project_keeps_every_name_it_has() {
    let world = World::default();
    let shop = world.project("prj_shop", "team_a", "shop", &["main", "fix"]);
    world.server("srv_a", "team_a", Some("95.217.0.1"), 0);
    let running = world.wanted(false);
    assert_eq!(running.len(), 3, "{running:?}");
    let project = block_on(world.projects.by_id(&shop)).unwrap().unwrap();
    world.projects.forget_project(&project.team, &project.name).unwrap();
    let stopped = weft_testkit::stopped_project().stopped;
    block_on(world.projects.create(Project { stopped, ..project })).unwrap();
    assert_eq!(world.wanted(false), running);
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
    block_on(weft_testkit::with_access(&world.projects, &api, &private)).unwrap();
    assert_eq!(
        world.wanted(false),
        [entry(&prev("prj_web", "main", "web"), &at), entry(&prod("prj_web", "web"), &at)]
    );
    block_on(weft_testkit::with_access(&world.projects, &api, &AccessPolicy::default())).unwrap();
    assert_eq!(world.wanted(false).len(), 5, "api's three names are back: {:?}", world.wanted(false));
}
