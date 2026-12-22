//! A person removing a server Weft made, whatever phase it is in (`specs/tla/ServerLifecycle.tla`, `RemoveByHand`).

use super::*;
use crate::server_removal::StillRuns;

/// Asks for a server in `kind`'s account whose answer the provider loses after it has made it.
fn lost_answer(world: &World, kind: CloudKind) -> CloudServer {
    world.cloud.lose_next_answer();
    let autoscaling = world.autoscaling();
    let asked = block_on(autoscaling.cloud().create_server(&world.cloud, kind, &test_release(), None));
    assert!(matches!(asked, Err(CloudError::Unanswered { .. })), "{asked:?}");
    let row = kept(world).pop().unwrap();
    assert_eq!((row.machine.clone(), world.machines()), (None, 1), "a machine nobody has the id of");
    row
}

/// A server in Hetzner whose answer was lost and whose agent has just called in, though no list shows its machine.
fn called_in_and_unlisted(world: &World) -> CloudServer {
    let row = lost_answer(world, CloudKind::Hetzner);
    world.cloud.leave_out_of_lists(&weft_domain::machine_name(&row.id), u32::MAX);
    world.clock.advance(weft_domain::RESERVATION_SETTLES);
    calls_in(world, &row.id);
    calls_in(world, &id("srv_own"));
    row
}

fn calls_in(world: &World, server: &ServerId) {
    let report = AgentReport::new("0.1.0", Some(4096));
    block_on(world.servers.seen(server, &world.team, &report, world.clock.now())).unwrap();
}

/// Time enough for a server to read as offline, in which only the team's own calls in.
fn goes_quiet(world: &World) {
    world.clock.advance(weft_domain::OFFLINE_AFTER);
    calls_in(world, &id("srv_own"));
}

/// `server` retired, as a removal cut short right after leaves it.
fn retire(world: &World, server: &CloudServer) {
    assert!(block_on(world.servers.stand(&server.id, Standing::Active, Standing::Draining, false)).unwrap());
    assert!(block_on(world.servers.retire(&server.id)).unwrap());
}

fn kept(world: &World) -> Vec<CloudServer> {
    block_on(world.clouds.servers(&world.team)).unwrap()
}

fn remove(world: &World, server: &CloudServer) -> Result<(), AutoscaleError> {
    block_on(world.autoscaling().remove(&world.cloud, server))
}

#[test]
fn removes_by_hand_only_a_server_on_which_no_app_is_placed() {
    let world = World::new(4096, "2", ScalingMode::Off);
    let busy = world.made_and_called_in(2048);
    let placement = Placement {
        project: ProjectId::parse("prj_1").unwrap(),
        environment: EnvTarget::Preview,
        server: busy.id.clone(),
        memory_mb: 256,
        placed_at: world.clock.now(),
    };
    block_on(world.servers.place(placement)).unwrap();
    let refused = block_on(world.autoscaling().remove(&world.cloud, &busy));
    assert_eq!(
        refused,
        Err(AutoscaleError::RunsApps(StillRuns { server: busy.id.clone(), apps: 1, draining: false }))
    );
    assert_eq!(world.standing(&busy.id), Standing::Active, "it goes back to work");
    let idle = world.made_and_called_in(2048);
    block_on(world.autoscaling().remove(&world.cloud, &idle)).unwrap();
    assert_eq!((world.machines(), world.standing(&idle.id)), (1, Standing::Retired));
}

/// `must-fail-byhand-forgets`: asked to delete a machine with no id, a provider says it has none, and Weft would have
/// forgotten a machine that goes on being billed.
#[test]
fn never_forgets_a_machine_whose_id_it_was_not_told() {
    for mode in [ScalingMode::Off, ScalingMode::On] {
        let world = World::new(4096, "2", mode);
        let row = lost_answer(&world, CloudKind::Hetzner);
        let refused = remove(&world, &row).unwrap_err().to_string();
        assert_eq!(
            refused,
            format!(
                "hetzner has not said yet whether it made {}, so Weft cannot remove it: try again in 10 min, when \
                 Weft asks hetzner what it holds",
                row.id
            )
        );
        assert_eq!(kept(&world), std::slice::from_ref(&row), "still counted, still known");
        world.clock.advance(weft_domain::RESERVATION_SETTLES);
        remove(&world, &row).unwrap();
        assert_eq!((world.machines(), kept(&world).len()), (0, 0), "found, and destroyed ({mode:?})");
        assert_eq!(world.standing(&row.id), Standing::Retired);
    }
}

#[test]
fn frees_a_place_whose_machine_was_never_made_when_it_is_removed() {
    let world = World::new(4096, "2", ScalingMode::Off);
    let row = CloudServer {
        id: id("srv_half"),
        team: world.team.clone(),
        kind: CloudKind::Hetzner,
        machine: None,
        region: "fra1".to_owned(),
        created_at: world.clock.now(),
        size: None,
        price: None,
    };
    assert_eq!(block_on(world.clouds.reserve(row.clone(), None)), Ok(weft_ports::Reserved::Kept));
    world.clock.advance(weft_domain::RESERVATION_SETTLES);
    remove(&world, &row).unwrap();
    assert!(kept(&world).is_empty());
}

/// The lists leave its machine out, and its agent says it is there: once it has gone quiet too, nothing says so.
#[test]
fn never_forgets_a_server_that_calls_in_and_frees_one_that_is_gone() {
    let world = World::new(4096, "2", ScalingMode::Off);
    let row = called_in_and_unlisted(&world);
    assert!(remove(&world, &row).unwrap_err().to_string().contains("try again in 1 min"));
    assert_eq!(kept(&world), std::slice::from_ref(&row));
    world.clock.advance(weft_domain::OFFLINE_AFTER);
    remove(&world, &row).unwrap();
    assert!(kept(&world).is_empty(), "deleted at the provider, then removed here");
    assert_eq!(world.standing(&row.id), Standing::Retired, "one that calls in again is never placed on");
}

/// `must-fail-quiet`: a server whose machine is gone holds its apps until someone moves them, and was forgotten with an
/// app still placed on it.
#[test]
fn never_forgets_a_quiet_server_in_no_list_while_an_app_is_placed_on_it() {
    for mode in [ScalingMode::Off, ScalingMode::On] {
        let world = World::new(4096, "2", mode);
        let row = called_in_and_unlisted(&world);
        let placement = Placement {
            project: ProjectId::parse("prj_1").unwrap(),
            environment: EnvTarget::Production,
            server: row.id.clone(),
            memory_mb: 256,
            placed_at: world.clock.now(),
        };
        block_on(world.servers.place(placement)).unwrap();
        goes_quiet(&world);
        let refused = remove(&world, &row);
        assert_eq!(
            refused,
            Err(AutoscaleError::RunsApps(StillRuns { server: row.id.clone(), apps: 1, draining: false }))
        );
        world.tick();
        assert_eq!(kept(&world), std::slice::from_ref(&row), "by a person or a look ({mode:?})");
        assert_eq!(world.standing(&row.id), Standing::Active, "it takes its app back if it calls in again");
        world.servers.forget_project(&ProjectId::parse("prj_1").unwrap());
        remove(&world, &row).unwrap();
        assert_eq!((kept(&world).len(), world.standing(&row.id)), (0, Standing::Retired));
    }
}

/// `must-fail-kept`: a removal cut short once the server was retired left a place under the limit held for good.
#[test]
fn frees_the_place_of_a_retired_server_in_no_list_once_its_agent_is_quiet() {
    for mode in [ScalingMode::Off, ScalingMode::On] {
        let world = World::new(4096, "2", mode);
        let row = called_in_and_unlisted(&world);
        retire(&world, &row);
        world.tick();
        assert_eq!(kept(&world), std::slice::from_ref(&row), "its agent calls in: its machine is there");
        goes_quiet(&world);
        let freed = world.tick().expect("it says so");
        assert_eq!(freed.what, format!("freed {}'s place: hetzner has it no more", row.id), "{mode:?}");
        assert!(kept(&world).is_empty());
    }
}

/// A server that cannot be destroyed yet, its machine's id not known, is nothing the pool waits for.
#[test]
fn adds_a_server_where_a_retired_one_has_no_machine_to_destroy_yet() {
    let world = World::new(4096, "3", ScalingMode::On);
    let row = called_in_and_unlisted(&world);
    retire(&world, &row);
    world.place("prj_1", 4096);
    let added = world.tick().expect("the pool is full");
    assert!(added.done && added.what.starts_with("added"), "{added:?}");
}

/// Its record is the tombstone an agent still booting meets: it is refused, never placed on.
#[test]
fn removes_a_server_still_booting_at_once_and_buries_it() {
    let world = World::new(4096, "2", ScalingMode::Off);
    let autoscaling = world.autoscaling();
    let (made, _) =
        block_on(autoscaling.cloud().create_server(&world.cloud, CloudKind::Hetzner, &test_release(), None))
            .unwrap();
    remove(&world, &made).unwrap();
    assert_eq!((world.machines(), kept(&world).len()), (0, 0));
    assert_eq!(world.standing(&made.id), Standing::Retired);
}

/// Scaling off means Weft adds and removes nothing by itself: it never meant forgetting what a person asked for there.
#[test]
fn asks_after_a_lost_answer_where_scaling_is_off_and_does_nothing_else_there() {
    let world = World::new(4096, "2", ScalingMode::Off);
    let row = lost_answer(&world, CloudKind::Hetzner);
    assert_eq!(world.tick(), None, "its answer may still be on its way");
    world.clock.advance(weft_domain::RESERVATION_SETTLES);
    let found = world.tick().expect("it says so");
    assert_eq!(found.what, format!("found {}: hetzner made it, though its answer was lost", row.id));
    assert!(kept(&world)[0].machine.is_some());
    world.clock.advance(weft_domain::BOOT_DEADLINE);
    let billed = world.tick().expect("it says that it is billed");
    assert_eq!(billed.what, format!("{} never called in, and stands in hetzner still", row.id));
    assert!(!billed.done, "never given up on by itself: scaling is off");
    assert_eq!(world.machines(), 1);
}

/// One account's trouble is not another's: the machine in the account it scales nothing in is found while the other's
/// token its provider refuses, whose own trouble is said too.
#[test]
fn asks_after_a_lost_answer_beside_an_account_whose_token_is_refused() {
    let world = World::new(4096, "2", ScalingMode::On);
    let autoscaling = world.autoscaling();
    let clouds = autoscaling.cloud();
    block_on(clouds.connect(&world.cloud, CloudKind::Vultr, "fra1", "2", "provider-token")).unwrap();
    lost_answer(&world, CloudKind::Vultr);
    block_on(clouds.create_server(&world.cloud, CloudKind::Hetzner, &test_release(), None)).unwrap();
    world.clock.advance(weft_domain::RESERVATION_SETTLES);
    let locked_out = FakeCloud::for_token("another-token");
    let look = || {
        let looked =
            world.look(|kind| Some(if kind == CloudKind::Hetzner { &locked_out } else { &world.cloud }));
        assert!(looked.failed.is_empty(), "{looked:?}");
        looked.wrote.into_iter().map(|entry| entry.what).collect::<Vec<_>>()
    };
    world.clock.advance(weft_domain::BOOT_DEADLINE);
    let wrote = look();
    assert!(wrote[0].starts_with("gave up on"), "{wrote:?}");
    assert!(wrote[1].ends_with("vultr made it, though its answer was lost"), "in the same look: {wrote:?}");
    let wrote = look();
    assert!(
        wrote[0].contains("which hetzner refuses to destroy"),
        "it says what it could not destroy: {wrote:?}"
    );
}
