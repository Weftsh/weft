//! What an app's production serves, or a team's edge, does not read back, as a row a later release wrote does not to this
//! one: its own names stay, everyone else's go on, and nothing is recorded that lets go of where a held one leads
//! (`specs/tla/EdgeGivenBack.tla`).

use weft_domain::{EdgeRecord, SpreadEvent};
use weft_ports::{EdgeStore, EdgeWritten, PublishedNameStore, SpreadStore};

use super::edge::edge_on;
use super::moves::shop_on_a;
use super::passes::taken_down;
use super::spreads::spread;
use super::*;

const EDGE: &str = "95.217.0.50";

fn team(id: &str) -> TeamId {
    TeamId::parse(id).unwrap()
}

/// shop of team_a on its srv_a at 95.217.0.1, blog of team_b at .2 and docs of team_c at .3.
fn three_teams() -> (World, ProjectId) {
    let world = World::default();
    let shop = world.project("prj_shop", "team_a", "shop", &["main"]);
    world.project("prj_blog", "team_b", "blog", &["main"]);
    world.project("prj_docs", "team_c", "docs", &["main"]);
    for (server, team, address) in [
        ("srv_a", "team_a", "95.217.0.1"),
        ("srv_b", "team_a", "95.217.0.4"),
        ("srv_c", "team_b", "95.217.0.2"),
        ("srv_d", "team_c", "95.217.0.3"),
    ] {
        world.server(server, team, Some(address), 0);
    }
    for environment in [EnvTarget::Production, EnvTarget::Preview] {
        world.place(&shop, environment, "srv_a");
    }
    (world, shop)
}

/// Where the provider says `name` leads.
fn leads(world: &World, name: &str) -> Vec<String> {
    world.dns.addresses(name).iter().map(ToString::to_string).collect()
}

/// Where the store's record says it does.
fn recorded(world: &World, name: &str) -> Vec<String> {
    let all = block_on(world.servers.published_names()).unwrap();
    let its = all.into_iter().filter(|kept| kept.name == name);
    its.flat_map(|kept| kept.addresses).map(|address| address.to_string()).collect()
}

/// Production's name of shop, and its preview's of main.
fn shops() -> [String; 2] {
    [prod("prj_shop", "shop"), prev("prj_shop", "main", "shop")]
}

/// team_b makes a project and team_c's is taken down: a pass gives the one its names and takes the other's away, at the
/// provider and in the record.
fn the_others_go_on(world: &World) -> Pass {
    world.project("prj_api", "team_b", "api", &["main"]);
    taken_down(world, &id("prj_docs"));
    let pass = world.pass(NOW);
    for made in [prod("prj_api", "api"), prev("prj_api", "main", "api")] {
        assert_eq!(
            (leads(world, &made), recorded(world, &made)),
            (vec!["95.217.0.2".into()], vec!["95.217.0.2".into()])
        );
    }
    for gone in [prod("prj_docs", "docs"), prev("prj_docs", "main", "docs")] {
        assert_eq!((leads(world, &gone), recorded(world, &gone)), (vec![], vec![]), "{gone}");
    }
    pass
}

#[test]
fn a_production_that_does_not_read_back_keeps_its_name_and_holds_up_no_other() {
    let (world, shop) = three_teams();
    world.pass(NOW);
    world.deployments.unread_alias(&shop, true);
    // Its preview's name does not hang on what production serves.
    world.server("srv_a", "team_a", Some("95.217.0.9"), 0);
    let held = the_others_go_on(&world).held;
    let unread = "deployments are unavailable right now: a row in `aliases` does not read back";
    assert_eq!(held, BTreeMap::from([(HeldBack::Production(shop), unread.to_owned())]));
    let [production, preview] = shops();
    for (name, at) in [(&production, "95.217.0.1"), (&preview, "95.217.0.9")] {
        assert_eq!(
            (leads(&world, name), recorded(&world, name)),
            (vec![at.into()], vec![at.into()]),
            "{name}"
        );
    }
}

#[test]
fn a_team_whose_edge_does_not_read_back_keeps_its_names_and_holds_up_no_other_team() {
    let (world, _) = three_teams();
    edge_on(&world.servers);
    world.pass(NOW);
    world.servers.fail_edge_of(&team("team_a"));
    let held = the_others_go_on(&world).held;
    let unread = "the server registry is unavailable: the edge does not read back";
    assert_eq!(held, BTreeMap::from([(HeldBack::Edge(team("team_a")), unread.to_owned())]));
    for name in shops() {
        assert_eq!(
            (leads(&world, &name), recorded(&world, &name)),
            (vec![EDGE.into()], vec![EDGE.into()]),
            "{name}"
        );
    }
}

/// The forwarding from the old server would end ten minutes after the record, with production's name still there.
#[test]
fn a_move_whose_apps_name_was_held_back_is_not_recorded_as_followed_and_another_is() {
    for (environment, recorded) in [(EnvTarget::Production, None), (EnvTarget::Preview, Some(NOW))] {
        let (world, shop) = shop_on_a();
        world.pass(NOW);
        let id = world.switched(&shop, environment);
        world.lead(&id);
        world.deployments.unread_alias(&shop, true);
        world.pass(NOW);
        assert_eq!(leads(&world, &shops()[0]), ["95.217.0.1"], "{environment:?}: as it was");
        assert_eq!(world.names_at(&id), recorded, "{environment:?}");
        world.deployments.unread_alias(&shop, false);
        world.pass(NOW);
        let home = if environment == EnvTarget::Production { "95.217.0.2" } else { "95.217.0.1" };
        assert_eq!(leads(&world, &shops()[0]), [home]);
        assert_eq!(world.names_at(&id), Some(NOW));
    }
}

#[test]
fn a_spread_whose_productions_name_was_held_back_is_not_recorded_as_left_and_another_is() {
    let world = World::default();
    for (server, address) in [("srv_a", "95.217.0.1"), ("srv_b", "95.217.0.2")] {
        world.server(server, "team_a", Some(address), 0);
    }
    let [shop, blog] = ["shop", "blog"].map(|name| {
        let project = world.project(&format!("prj_{name}"), "team_a", name, &["main"]);
        world.place(&project, EnvTarget::Production, "srv_a");
        spread(&world, &project, "srv_b", &[SpreadEvent::Serve]);
        project
    });
    world.pass(NOW);
    let srv_b = ServerId::parse("srv_b").unwrap();
    for project in [&shop, &blog] {
        assert!(block_on(world.servers.advance_spread(project, &srv_b, SpreadEvent::End)).unwrap());
    }
    let left = |project: &ProjectId| {
        let all = block_on(world.servers.spreads()).unwrap();
        all.into_iter().find(|spread| &spread.project == project).unwrap().left_at
    };
    world.deployments.unread_alias(&shop, true);
    world.pass(NOW);
    assert_eq!(leads(&world, &shops()[0]), ["95.217.0.1", "95.217.0.2"], "still at the server it leaves");
    assert_eq!((left(&shop), left(&blog)), (None, Some(NOW)));
    world.deployments.unread_alias(&shop, false);
    world.pass(NOW);
    assert_eq!(left(&shop), Some(NOW));
}

/// The model's `must-fail-held`: the address would go to another customer with production's name on it.
#[test]
fn an_edge_at_whose_address_a_name_was_held_back_is_not_recorded_as_left_and_another_is() {
    let (world, shop) = three_teams();
    let ours = edge_on(&world.servers);
    let theirs = EdgeRecord {
        team: team("team_b"),
        address_id: "ip-2".into(),
        address: "95.217.0.60".parse().unwrap(),
        holder: Some(ServerId::parse("srv_c").unwrap()),
        standby: None,
        ..ours.clone()
    };
    assert!(matches!(block_on(world.servers.start_edge(&theirs)).unwrap(), EdgeWritten::Done(_)));
    world.pass(NOW);
    for edge in [&ours, &theirs] {
        block_on(world.servers.end_edge(&edge.team, 1, NOW)).unwrap();
    }
    let left = |edge: &EdgeRecord| block_on(world.servers.edge(&edge.team)).unwrap().unwrap().names_left;
    world.deployments.unread_alias(&shop, true);
    world.pass(NOW);
    assert_eq!(leads(&world, &shops()[0]), [EDGE], "still at the address");
    assert_eq!((left(&ours), left(&theirs)), (None, Some(NOW)));
    world.deployments.unread_alias(&shop, false);
    world.pass(NOW);
    assert_eq!((leads(&world, &shops()[0]), left(&ours)), (vec!["95.217.0.1".into()], Some(NOW)));
}

#[test]
fn a_pass_that_held_a_name_back_has_not_settled_everything_and_the_next_brings_it_up_to_date() {
    let (world, shop) = three_teams();
    world.pass(NOW);
    let settled = |last: &Pass| block_on(world.names(false).settled(last, NOW)).unwrap();
    world.deployments.unread_alias(&shop, true);
    world.server("srv_a", "team_a", Some("95.217.0.9"), 0);
    let held = world.pass(NOW);
    world.deployments.unread_alias(&shop, false);
    assert!(!settled(&held));
    let next = world.pass(NOW);
    assert_eq!(next.held, BTreeMap::new());
    assert_eq!(leads(&world, &shops()[0]), ["95.217.0.9"]);
    assert!(settled(&next));

    // Its row reads again and says what a pass that could not read it went by, and the names are not there yet.
    let edge = edge_on(&world.servers);
    world.pass(NOW);
    world.servers.fail_edge_of(&edge.team);
    let held = world.pass(NOW);
    world.servers.mend_edges();
    assert!(block_on(world.servers.forget_edge(&edge.team, edge.revision)).unwrap());
    assert_eq!(block_on(world.names(false).wanted(NOW)).unwrap(), held.wanted);
    assert!(!settled(&held));
    world.pass(NOW);
    assert_eq!(leads(&world, &shops()[0]), ["95.217.0.9"]);
}

#[test]
fn a_database_that_goes_away_as_a_pass_asks_for_a_row_alone_fails_the_pass_which_changes_nothing() {
    let world = World::default();
    let shop = world.project("prj_shop", "team_a", "shop", &["main"]);
    world.server("srv_a", "team_a", Some("95.217.0.1"), 0);
    world.pass(NOW);
    world.server("srv_a", "team_a", Some("95.217.0.9"), 0);
    world.deployments.unread_alias(&shop, true);
    // After the list of what each project routes, which read this one's deployments.
    world.deployments.fail_reads_after(1);
    let failed = block_on(world.names(false).reconcile(NOW));
    let lost = "deployments are unavailable right now: the connection was lost";
    assert_eq!(failed, Err(NamesError::Unavailable(lost.to_owned())));
    for name in shops() {
        assert_eq!(leads(&world, &name), ["95.217.0.1"], "{name}");
    }
}
