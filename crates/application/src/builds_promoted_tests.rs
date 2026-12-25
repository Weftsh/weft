//! A deployment made as a preview and pointed at by production itself, as before decision 0248
//! (`specs/tla/Promotion.tla`): production's server builds it again wherever production is.

use weft_domain::kept::{CacheArea, KeptObject};
use weft_domain::{
    AgentReport, BuildEnd, EnvTarget, JobKind, Move, MoveCause, MoveId, MovePhase, Placement, RevisionId,
    RevisionStatus, ServerLabel, Spread, SpreadPhase, TeamId, Timestamp,
};
use weft_ports::{DeploymentStore, MoveStore, ServerStore, SpreadStore};
use weft_testkit::block_on;

use crate::deployments::DeployError;

use super::{World, live_on_s1, project, server};

#[path = "placing_memory_tests.rs"]
mod memory;

#[test]
fn rebuilds_only_a_ready_revision_of_an_app_placed_on_the_server_that_asks() {
    let world = World::new();
    let revision = live_on_s1(&world, &"c".repeat(40));
    let rebuild = |revision: &RevisionId, on: &str, folder: &str| {
        block_on(world.builds().rebuild(&[project()], &project(), revision, &server(on), folder, false))
            .unwrap()
    };
    assert_eq!(rebuild(&revision, "s2", "f1"), None, "shop is placed on s1, not s2");
    assert_eq!(rebuild(&revision, "s1", "../../etc"), None, "a folder name that is not plain");
    let (building, _) = block_on(world.builds().deploy(&project(), "main", None)).unwrap();
    assert_eq!(rebuild(&building.id, "s1", "f1"), None, "still building: its build is under way");
    assert_eq!(rebuild(&RevisionId::parse("rev_unknown").unwrap(), "s1", "f1"), None);
}

fn called_in(world: &World, id: &str, memory_mb: u64) {
    called_in_from(world, id, memory_mb, "0.1.0");
}

fn called_in_from(world: &World, id: &str, memory_mb: u64, release: &str) {
    let router_version = Some(release.to_owned());
    let report = AgentReport { router_version, ..AgentReport::new(release, Some(memory_mb)) };
    block_on(world.servers.seen(&server(id), &TeamId::first(), &report, Timestamp::from_millis(1_000)))
        .unwrap();
}

/// A ready preview of `feature`, built on `on`, where shop's previews are placed from then on.
fn preview_on(world: &World, on: &str) -> RevisionId {
    preview_of(world, on, Some("d".repeat(40)))
}

/// One deployed from a folder, which has no commit (decision 0096).
fn folder_on(world: &World, on: &str) -> RevisionId {
    preview_of(world, on, None)
}

fn preview_of(world: &World, on: &str, commit: Option<String>) -> RevisionId {
    let (preview, _) = block_on(world.builds().deploy(&project(), "feature", None)).unwrap();
    let job = block_on(world.builds().claim(&server(on), &TeamId::first(), &[project()])).unwrap().unwrap();
    block_on(world.builds().report(&job.id, &server(on), BuildEnd::Ready, Vec::new(), commit, None)).unwrap();
    preview.id
}

/// Production pointed at `preview` itself, as promoting it did before decision 0248, and as it may be still.
fn points_at(world: &World, preview: &RevisionId) {
    let id = project().id;
    let mut alias = block_on(world.deployments.alias(&id)).unwrap();
    let read = alias.version();
    alias.promote(preview, RevisionStatus::Ready, read).unwrap();
    block_on(world.deployments.save_alias(&id, &alias, read)).unwrap();
}

/// The same, production placed first, as promoting placed it from decision 0036 on.
fn promoted_itself(world: &World, preview: &RevisionId) {
    let found = block_on(world.builds().deployments().find(&project().id, preview)).unwrap();
    block_on(world.builds().place_production(&[project()], &project(), &found)).unwrap();
    points_at(world, preview);
}

/// shop's production, placed on s1, and a preview of it built on s2 and then promoted, with s3 beside them.
fn promoted(world: &World) -> RevisionId {
    called_in(world, "s1", 8192);
    live_on_s1(world, &"c".repeat(40));
    called_in(world, "s2", 16384);
    called_in(world, "s3", 4096);
    let preview = preview_on(world, "s2");
    let on_s1 =
        block_on(world.builds().rebuild(&[project()], &project(), &preview, &server("s1"), "f0", false))
            .unwrap();
    assert_eq!(on_s1, None, "a preview runs where the previews are, not on production's server");
    promoted_itself(world, &preview);
    assert_eq!(placed(world, EnvTarget::Production), Some(server("s1")), "a promote moves no app");
    preview
}

fn takes_only_previews(world: &World, id: &str) {
    let labels = ServerLabel::parse_set("preview").unwrap();
    assert!(block_on(world.servers.label(&TeamId::first(), &server(id), labels)).unwrap());
}

fn placed(world: &World, environment: EnvTarget) -> Option<weft_domain::ServerId> {
    let placements = block_on(world.servers.placements()).unwrap();
    placements.into_iter().find(|p| p.environment == environment).map(|p| p.server)
}

fn rebuilt(world: &World, revision: &RevisionId, on: &str) -> Option<EnvTarget> {
    let job = block_on(world.builds().rebuild(&[project()], &project(), revision, &server(on), "f1", false))
        .unwrap()?;
    assert_eq!(job.kind.only_for(), Some(&server(on)));
    let JobKind::Build { environment, .. } = job.kind else { panic!("a build") };
    Some(environment)
}

#[test]
fn builds_a_promoted_preview_again_on_the_server_production_is_placed_on() {
    let world = World::new();
    let preview = promoted(&world);
    // As the preview it was made as: its variables never change (decision 0065).
    assert_eq!(rebuilt(&world, &preview, "s1"), Some(EnvTarget::Preview));
    assert_eq!(rebuilt(&world, &preview, "s2"), Some(EnvTarget::Preview), "and where the previews are");
    assert_eq!(rebuilt(&world, &preview, "s3"), None, "nothing of shop runs on s3");
}

/// Where a promoted preview runs is where production is: what that server made of it is sealed for it, and the app's
/// next server starts from it (decision 0227).
#[test]
fn the_server_that_runs_a_promoted_preview_as_production_keeps_its_build_and_its_caches() {
    let world = World::new();
    let preview = promoted(&world);
    assert_eq!(rebuilt(&world, &preview, "s1"), Some(EnvTarget::Preview));
    let own = |object: &KeptObject, id: &str| {
        block_on(world.builds().may_keep(&project(), object, &server(id), None)).unwrap()
    };
    let (area, project) = (CacheArea::Pages, project().id);
    let build = KeptObject::Build { project: project.clone(), revision: preview.clone() };
    let caches = KeptObject::AppCaches { area, project, revision: preview };
    for object in [build, caches] {
        assert!(own(&object, "s1"), "production runs it there: {object:?}");
        assert!(own(&object, "s2"), "and the previews' server runs it as the preview it is: {object:?}");
        assert!(!own(&object, "s3"), "nothing of shop runs on s3: {object:?}");
    }
}

/// Books production's move from `from` to s3.
fn moves_to_s3(world: &World, from: &str) {
    let booking = Move {
        id: MoveId::parse("mov_1").unwrap(),
        team: TeamId::first(),
        project: project().id,
        environment: EnvTarget::Production,
        from: server(from),
        to: server("s3"),
        memory_mb: 512,
        phase: MovePhase::Booked,
        cause: MoveCause::Drain,
        booked_at: Timestamp::from_millis(0),
        changed_at: Timestamp::from_millis(0),
        names_at: None,
        led_at: None,
        why: None,
    };
    assert!(block_on(world.servers.book(booking)).unwrap());
}

#[test]
fn builds_a_promoted_preview_again_on_the_server_production_moves_to() {
    let world = World::new();
    let preview = promoted(&world);
    moves_to_s3(&world, "s1");
    assert_eq!(rebuilt(&world, &preview, "s3"), Some(EnvTarget::Preview));
}

/// An agent up to 0.1.11 takes production and the previews it was promoted from for one app; a later one parts them.
#[test]
fn builds_a_promoted_preview_elsewhere_only_once_the_server_it_leaves_can_keep_its_previews() {
    let world = World::new();
    called_in(&world, "s1", 8192);
    let preview = preview_on(&world, "s1");
    promoted_itself(&world, &preview);
    assert_eq!(placed(&world, EnvTarget::Production), Some(server("s1")), "both run on s1");
    called_in(&world, "s3", 4096);
    moves_to_s3(&world, "s1");
    assert_eq!(
        rebuilt(&world, &preview, "s3"),
        None,
        "s1 would hold production's visitors, and stop neither"
    );
    assert_eq!(rebuilt(&world, &preview, "s1"), Some(EnvTarget::Preview), "s1 serves both meanwhile");
    called_in_from(&world, "s1", 8192, "0.1.12");
    assert_eq!(rebuilt(&world, &preview, "s3"), Some(EnvTarget::Preview), "s1 parts the two now");
}

#[test]
fn builds_a_promoted_preview_again_on_a_server_production_spreads_to() {
    let world = World::new();
    let preview = promoted(&world);
    let spread = Spread {
        team: TeamId::first(),
        project: project().id,
        server: server("s3"),
        memory_mb: 512,
        phase: SpreadPhase::Starting,
        made_at: Timestamp::from_millis(1_000),
        left_at: None,
    };
    assert!(block_on(world.servers.spread(spread, Timestamp::from_millis(0))).unwrap());
    assert_eq!(rebuilt(&world, &preview, "s3"), Some(EnvTarget::Preview));
}

#[test]
fn builds_a_promoted_preview_again_on_the_server_production_fails_over_to() {
    let world = World::new();
    let preview = promoted(&world);
    let report = AgentReport::new("0.1.0", Some(4096));
    let (last, now) = (Timestamp::from_millis(1_000), Timestamp::from_millis(200_000));
    block_on(world.servers.seen(&server("s3"), &TeamId::first(), &report, now)).unwrap();
    let app = block_on(world.servers.placements()).unwrap();
    let app: &Placement = app.iter().find(|p| p.environment == EnvTarget::Production).unwrap();
    assert!(
        block_on(world.servers.fail_over(app, &server("s3"), app.memory_mb, last, now, "s1 failed")).unwrap()
    );
    assert_eq!(rebuilt(&world, &preview, "s3"), Some(EnvTarget::Preview));
}

#[test]
fn places_a_production_that_never_built_where_its_promoted_preview_was_built() {
    let world = World::new();
    called_in(&world, "s1", 4096);
    called_in(&world, "s2", 2048);
    let preview = preview_on(&world, "s1");
    assert_eq!(placed(&world, EnvTarget::Production), None, "nothing in production yet");
    let building = block_on(world.builds().deploy(&project(), "feature", None)).unwrap().0;
    assert!(
        block_on(world.builds().promote(&[project()], &project(), &building.id)).is_err(),
        "still building"
    );
    assert_eq!(placed(&world, EnvTarget::Production), None, "a promote that is refused places nothing");
    promoted_itself(&world, &preview);
    assert_eq!(placed(&world, EnvTarget::Production), Some(server("s1")), "s1 has the build");
}

#[test]
fn places_a_promoted_preview_where_production_apps_go_when_its_own_server_takes_only_previews() {
    let world = World::new();
    called_in(&world, "s1", 4096);
    let preview = preview_on(&world, "s1");
    called_in(&world, "s2", 2048);
    takes_only_previews(&world, "s1");
    promoted_itself(&world, &preview);
    assert_eq!(placed(&world, EnvTarget::Production), Some(server("s2")));
    assert_eq!(rebuilt(&world, &preview, "s2"), Some(EnvTarget::Preview), "which builds it again");
}

#[test]
fn places_a_promoted_preview_with_the_previews_when_production_fits_nowhere() {
    let world = World::new();
    called_in(&world, "s1", 300);
    let preview = preview_on(&world, "s1");
    promoted_itself(&world, &preview);
    assert_eq!(placed(&world, EnvTarget::Production), Some(server("s1")), "s1 runs it already");
}

#[test]
fn places_a_preview_promoted_before_promotes_placed_anything_once_a_server_lacks_it() {
    let world = World::new();
    called_in(&world, "s1", 4096);
    called_in(&world, "s2", 2048);
    let preview = preview_on(&world, "s1");
    points_at(&world, &preview);
    assert_eq!(placed(&world, EnvTarget::Production), None);
    assert_eq!(rebuilt(&world, &preview, "s2"), None, "s2 was told to serve it, as every server was");
    assert_eq!(placed(&world, EnvTarget::Production), Some(server("s1")));
}

/// One waiting for a server that does not call holds up no other server's claims with every team's rows.
#[test]
fn a_claim_reads_where_apps_are_placed_only_while_a_deploy_waits() {
    let world = World::new();
    let preview = promoted(&world);
    assert_eq!(rebuilt(&world, &preview, "s1"), Some(EnvTarget::Preview));
    let read = world.servers.whole_reads();
    let claim =
        |on: &str| block_on(world.builds().claim(&server(on), &TeamId::first(), &[project()])).unwrap();
    assert_eq!(claim("s2"), None, "s1 alone builds it again");
    assert!(claim("s1").is_some_and(|job| job.kind.revision() == &preview));
    assert_eq!(world.servers.whole_reads(), read, "every team's placements, moves and spreads");
}

/// s1, which takes only previews, with a preview deployed from a folder, and s2, where a production deploy would go.
fn folder_beside_a_production_server() -> (World, RevisionId) {
    let world = World::new();
    called_in(&world, "s1", 4096);
    let folder = folder_on(&world, "s1");
    called_in(&world, "s2", 2048);
    takes_only_previews(&world, "s1");
    (world, folder)
}

#[test]
fn places_a_promoted_folder_where_it_was_built_since_no_other_server_can_build_it() {
    let (world, folder) = folder_beside_a_production_server();
    promoted_itself(&world, &folder);
    assert_eq!(placed(&world, EnvTarget::Production), Some(server("s1")), "s2 would answer 503 for ever");
}

/// Another project's previews, holding 512 MB, placed on `on` as another control plane may place it.
fn another_app_takes(servers: &weft_adapter_fakes::MemoryServers, on: &str) {
    let (project, environment) = (weft_domain::ProjectId::parse("prj_other").unwrap(), EnvTarget::Preview);
    let placed_at = Timestamp::from_millis(1_000);
    let other = Placement { project, environment, server: server(on), memory_mb: 512, placed_at };
    assert!(block_on(servers.place(other)).unwrap().is_some());
}

#[test]
fn places_a_promoted_folder_where_it_was_built_however_full_that_server_is() {
    let world = World::new();
    called_in(&world, "s1", 768);
    let folder = folder_on(&world, "s1");
    another_app_takes(&world.servers, "s1");
    called_in(&world, "s2", 4096);
    promoted_itself(&world, &folder);
    assert_eq!(placed(&world, EnvTarget::Production), Some(server("s1")), "s2 cannot build it");
}

/// s1, with the previews, has room for production until right after the look at the team's servers.
#[test]
fn places_a_promoted_preview_elsewhere_when_the_room_beside_the_previews_is_taken_meanwhile() {
    for (s2, lands_on) in [(4096, "s2"), (256, "s1")] {
        let world = World::new();
        called_in(&world, "s1", 1000);
        let preview = preview_on(&world, "s1");
        called_in(&world, "s2", s2);
        world.servers.after_the_next_look(|servers| another_app_takes(servers, "s1"));
        promoted_itself(&world, &preview);
        let on = placed(&world, EnvTarget::Production);
        assert_eq!(on, Some(server(lands_on)), "s2 has {s2} MB, and with the previews at the latest");
    }
}

#[test]
fn never_goes_back_to_a_deployment_made_as_a_preview() {
    let (world, folder) = folder_beside_a_production_server();
    let after = preview_on(&world, "s1");
    // Promoted before promotes placed anything.
    for revision in [&folder, &after] {
        points_at(&world, revision);
    }
    let back = block_on(world.builds().rollback(&[project()], &project()));
    assert_eq!(back, Err(DeployError::MadeAsPreview(folder).into()), "it holds the previews' key");
    assert_eq!(world.production(), Some(after), "production serves what it served");
    assert_eq!(placed(&world, EnvTarget::Production), None);
}

#[test]
fn places_a_folder_promoted_before_promotes_placed_anything_once_a_server_lacks_it() {
    // With a bucket another server takes its build, where it holds it: production goes where the build is for certain.
    for takes_kept in [false, true] {
        let (world, folder) = folder_beside_a_production_server();
        points_at(&world, &folder);
        let (ours, on) = ([project()], server("s2"));
        let asked =
            block_on(world.builds().rebuild(&ours, &project(), &folder, &on, "f0", takes_kept)).unwrap();
        assert_eq!(asked, None, "it is s1's to run");
        assert_eq!(placed(&world, EnvTarget::Production), Some(server("s1")));
    }
}
