//! Who may keep what in a team's bucket (decision 0227), as a server that holds the bucket's key would try it.

use weft_domain::build_cache::CacheKind;
use weft_domain::job::KEEPS_WITHIN;
use weft_domain::kept::{CacheArea, KeptObject};
use weft_domain::{
    BuildEnd, EnvTarget, Job, Move, MoveCause, MoveEvent, MoveId, MovePhase, RevisionId, Spread, SpreadPhase,
    TeamId, Timestamp,
};
use weft_ports::{MoveStore, SpreadStore};
use weft_testkit::block_on;

use super::{World, project, server};

fn build(revision: &RevisionId) -> KeptObject {
    KeptObject::Build { project: project().id, revision: revision.clone() }
}

fn caches(revision: &RevisionId) -> KeptObject {
    KeptObject::AppCaches { area: CacheArea::Pages, project: project().id, revision: revision.clone() }
}

fn cache(kind: CacheKind) -> KeptObject {
    KeptObject::BuildCache { project: project().id, kind }
}

impl World {
    fn may_keep(&self, object: &KeptObject, id: &str, job: Option<&Job>) -> bool {
        let job = job.map(|job| &job.id);
        block_on(self.builds().may_keep(&project(), object, &server(id), job)).unwrap()
    }

    /// `branch` deployed, built ahead on `srv_build` and live on `srv_app`: its revision and the build server's job.
    fn live(&self, branch: &str) -> (RevisionId, Job) {
        let (revision, _) = block_on(self.builds().deploy(&project(), branch, None)).unwrap();
        assert_eq!(self.asks("srv_app").job, None, "its job waits for the prebuild");
        let ahead = self.asks("srv_build").job.unwrap();
        self.report(&ahead, "srv_build", BuildEnd::Ready);
        let deploy = self.asks("srv_app").job.unwrap();
        self.report(&deploy, "srv_app", BuildEnd::Ready);
        (revision.id, ahead)
    }
}

#[test]
fn the_server_an_app_runs_on_keeps_all_that_is_the_apps_and_nothing_of_the_projects_previews() {
    let world = World::new();
    let (revision, _) = world.live("main");
    for own in [build(&revision), caches(&revision), cache(CacheKind::Production)] {
        assert!(world.may_keep(&own, "srv_app", None), "{own:?}");
        assert!(!world.may_keep(&own, "srv_other", None), "a server that runs nothing of it: {own:?}");
        assert!(!world.may_keep(&own, "srv_build", None), "nor the build server, naming no job: {own:?}");
    }
    assert!(!world.may_keep(&cache(CacheKind::Previews), "srv_app", None), "no preview runs there");
    let unknown = RevisionId::parse("rev_nope").unwrap();
    assert!(!world.may_keep(&build(&unknown), "srv_app", None), "no such deployment");
    let another = KeptObject::BuildCache {
        project: weft_domain::ProjectId::parse("prj_2").unwrap(),
        kind: CacheKind::Production,
    };
    assert!(!world.may_keep(&another, "srv_app", None), "another project's");
}

#[test]
fn a_server_of_previews_alone_keeps_nothing_of_production() {
    let world = World::new();
    let (production, _) = world.live("main");
    // The team's servers taken apart: previews go to a server of their own.
    world.calls_in("srv_app", "prod", false);
    world.calls_in("srv_previews", "preview", false);
    let (preview, _) = block_on(world.builds().deploy(&project(), "feature", None)).unwrap();
    assert_eq!(world.asks("srv_previews").job, None);
    let ahead = world.asks("srv_build").job.unwrap();
    world.report(&ahead, "srv_build", BuildEnd::Ready);
    let own = world.asks("srv_previews").job.unwrap();
    for (object, may) in [
        (build(&preview.id), true),
        (caches(&preview.id), true),
        (cache(CacheKind::Previews), true),
        (build(&production), false),
        (caches(&production), false),
        (cache(CacheKind::Production), false),
    ] {
        assert_eq!(world.may_keep(&object, "srv_previews", None), may, "{object:?}");
        assert_eq!(
            world.may_keep(&object, "srv_previews", Some(&own)),
            may,
            "naming its own job: {object:?}"
        );
    }
}

/// Production runs it whatever it was made as, on servers that may run no preview (`specs/tla/Promotion.tla`).
#[test]
fn productions_server_keeps_a_promoted_preview_while_production_serves_it() {
    let world = World::new();
    let (production, _) = world.live("main");
    world.calls_in("srv_app", "prod", false);
    world.calls_in("srv_previews", "preview", false);
    let (preview, _) = block_on(world.builds().deploy(&project(), "feature", None)).unwrap();
    assert_eq!(world.asks("srv_previews").job, None);
    let ahead = world.asks("srv_build").job.unwrap();
    world.report(&ahead, "srv_build", BuildEnd::Ready);
    let own = world.asks("srv_previews").job.unwrap();
    world.report(&own, "srv_previews", BuildEnd::Ready);
    let promote = |to: &RevisionId| block_on(world.builds().promote(&project(), to)).unwrap();
    assert!(!world.may_keep(&build(&preview.id), "srv_app", None), "a preview, which runs elsewhere");
    promote(&preview.id);
    for own in [build(&preview.id), caches(&preview.id)] {
        assert!(world.may_keep(&own, "srv_app", None), "{own:?}");
        assert!(!world.may_keep(&own, "srv_other", None), "{own:?}");
    }
    assert!(
        !world.may_keep(&cache(CacheKind::Previews), "srv_app", None),
        "the previews' cache stays theirs"
    );
    promote(&production);
    assert!(!world.may_keep(&build(&preview.id), "srv_app", None), "production serves another");
}

#[test]
fn a_build_server_keeps_what_its_own_build_made_while_it_builds_and_for_a_day() {
    let world = World::new();
    let (revision, _) = block_on(world.builds().deploy(&project(), "main", None)).unwrap();
    assert_eq!(world.asks("srv_app").job, None);
    let ahead = world.asks("srv_build").job.unwrap();
    let kept = [build(&revision.id), cache(CacheKind::Production)];
    for own in &kept {
        assert!(world.may_keep(own, "srv_build", Some(&ahead)), "holding the job: {own:?}");
        assert!(!world.may_keep(own, "srv_other", Some(&ahead)), "another server naming it: {own:?}");
    }
    assert!(!world.may_keep(&cache(CacheKind::Previews), "srv_build", Some(&ahead)), "not what it builds");
    world.report(&ahead, "srv_build", BuildEnd::Ready);
    for own in &kept {
        assert!(world.may_keep(own, "srv_build", Some(&ahead)), "done, its cache is sent after: {own:?}");
        assert!(!world.may_keep(own, "srv_other", Some(&ahead)), "{own:?}");
    }
    let deploy = world.asks("srv_app").job.unwrap();
    world.report(&deploy, "srv_app", BuildEnd::Ready);
    let later = world.live("main").0;
    assert!(!world.may_keep(&build(&later), "srv_build", Some(&ahead)), "that job built another revision");
    world.wait(KEEPS_WITHIN.as_secs());
    for own in &kept {
        assert!(!world.may_keep(own, "srv_build", Some(&ahead)), "a day on: {own:?}");
    }
}

#[test]
fn a_build_that_failed_or_whose_lease_ran_out_keeps_nothing() {
    let world = World::new();
    let (revision, _) = block_on(world.builds().deploy(&project(), "main", None)).unwrap();
    assert_eq!(world.asks("srv_app").job, None);
    let ahead = world.asks("srv_build").job.unwrap();
    world.wait(31);
    assert!(!world.may_keep(&build(&revision.id), "srv_build", Some(&ahead)), "its lease ran out");
    let again = world.asks("srv_build").job.unwrap();
    world.report(&again, "srv_build", BuildEnd::Failed("npm ci exited with 1".to_owned()));
    assert!(!world.may_keep(&cache(CacheKind::Production), "srv_build", Some(&again)));
}

#[test]
fn a_server_an_app_moves_or_spreads_to_keeps_the_apps_while_it_does() {
    let world = World::new();
    world.wait(1);
    world.calls_in("srv_next", "prod", false);
    let (revision, _) = world.live("main");
    assert!(!world.may_keep(&caches(&revision), "srv_next", None));
    let id = MoveId::parse("mov_1").unwrap();
    let booking = Move {
        id: id.clone(),
        team: TeamId::first(),
        project: project().id,
        environment: EnvTarget::Production,
        from: server("srv_app"),
        to: server("srv_next"),
        memory_mb: 512,
        phase: MovePhase::Booked,
        cause: MoveCause::Drain,
        booked_at: Timestamp::from_millis(0),
        changed_at: Timestamp::from_millis(0),
        names_at: None,
        why: None,
    };
    assert!(block_on(world.servers.book(booking)).unwrap());
    assert!(world.may_keep(&caches(&revision), "srv_next", None), "it runs there before the move is over");
    assert!(world.may_keep(&caches(&revision), "srv_app", None), "and still here");
    let now = Timestamp::from_millis(1);
    assert!(block_on(world.servers.advance(&id, MoveEvent::Cancel, now, None)).unwrap());
    assert!(!world.may_keep(&caches(&revision), "srv_next", None), "called off");
    let spread = Spread {
        team: TeamId::first(),
        project: project().id,
        server: server("srv_next"),
        memory_mb: 512,
        phase: SpreadPhase::Starting,
        made_at: now,
        left_at: None,
    };
    assert!(block_on(world.servers.spread(spread, Timestamp::from_millis(0))).unwrap());
    assert!(world.may_keep(&caches(&revision), "srv_next", None), "spread there");
    assert!(!world.may_keep(&cache(CacheKind::Previews), "srv_next", None), "production alone is spread");
}
