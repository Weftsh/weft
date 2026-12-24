//! No move is booked for an app that has its only build on the server it would leave (`BooksWhatCanGo` and `DrainEnds`
//! in `specs/tla/UnroutedMoves.tla`).

use super::*;
use crate::only_builds::BuildsKept;

const ONE: &str = "no other server can get the build of shop's production, which was deployed from a folder (connect a \
                   bucket with `weft storage connect` and deploy it again, or deploy it from its repository): srv_1 \
                   keeps its apps";

impl World {
    pub(in crate::moving::tests) fn builds(&self) -> BuildsKept<'_, MemoryDeployments> {
        BuildsKept { deployments: &self.deployments, bucket: self.bucket }
    }

    fn relieve(&self, name: &str) -> Option<Move> {
        let (from, to, project) = (server("srv_1"), server("srv_3"), ProjectId::parse(name).unwrap());
        let production = EnvTarget::Production;
        block_on(self.moving().relieve(&from, &to, &project, production, &self.builds())).unwrap()
    }

    /// The move under way goes the whole way, and the loop takes a turn.
    fn arrives(&self, moving: &Move) {
        for (from, step) in [
            (&moving.to, MoveStep::Staged),
            (&moving.from, MoveStep::Stopped),
            (&moving.to, MoveStep::Running),
        ] {
            assert!(self.report(from.as_str(), &moving.id, step));
        }
        self.step();
    }
}

fn failed() -> BuildEnd {
    BuildEnd::Failed("npm ci exited with 1".to_owned())
}

/// Every two deployments of an app, each from a commit or a folder and ready, failed or still building, with a bucket,
/// without one or with that not read, the app taken down or not: a drain and the autoscaler book its move unless what
/// is routed of it came from a folder and no bucket is known to keep it.
#[test]
fn a_move_is_booked_only_for_an_app_another_server_can_get_the_build_of() {
    let ends = [Some(BuildEnd::Ready), Some(failed()), None];
    let mut every = Vec::new();
    for commit in [Some("a"), None] {
        every.extend(ends.iter().map(|end| (commit, end.clone())));
    }
    let mut refused = 0;
    for (older, newer) in every.iter().flat_map(|older| every.iter().map(move |newer| (older, newer))) {
        let known = [Some(false), Some(true), None];
        for (bucket, down) in known.into_iter().flat_map(|bucket| [(bucket, false), (bucket, true)]) {
            let apps = || {
                let mut apps = nothing_deployed();
                apps.world.bucket = bucket;
                for (commit, end) in [older, newer] {
                    apps.deployed("docs", *commit, end.clone());
                }
                if down {
                    apps.take_down("docs");
                }
                apps
            };
            let live = [newer, older].into_iter().find(|(_, end)| *end == Some(BuildEnd::Ready));
            let only_here = bucket != Some(true) && live.is_some_and(|(commit, _)| commit.is_none());
            let case = format!("{older:?}, then {newer:?}, bucket: {bucket:?}, down: {down}");
            let drained = apps();
            let answer = drained.world.drain("srv_1");
            assert_eq!(answer.is_err(), only_here, "{case}");
            let unread = answer == Err(MoveError::BucketUnread);
            assert_eq!(unread, only_here && bucket.is_none(), "no guess is said: {case}");
            let moving = block_on(drained.world.servers.moving()).unwrap();
            assert_eq!(moving.is_empty(), only_here, "{case}");
            let standing = if only_here { Standing::Active } else { Standing::Draining };
            assert_eq!(drained.world.standing("srv_1"), standing, "{case}");
            let relieved = apps();
            assert_eq!(relieved.world.relieve("docs").is_none(), only_here, "{case}");
            assert!(relieved.world.log().is_empty(), "the autoscaler writes what it did: {case}");
            refused += u32::from(only_here);
        }
    }
    assert!(refused > 0);
}

#[test]
fn a_drain_is_refused_as_a_whole_when_a_later_app_has_its_only_build_there() {
    let apps = live();
    apps.deployed("shop", None, Some(BuildEnd::Ready));
    assert_eq!(apps.world.drain("srv_1").unwrap_err().to_string(), ONE);
    assert!(block_on(apps.world.servers.moving()).unwrap().is_empty(), "docs would have gone first");
    assert_eq!((apps.world.standing("srv_1"), apps.world.log().len()), (Standing::Active, 0));
    apps.deployed("docs", None, Some(BuildEnd::Ready));
    assert_eq!(
        apps.world.drain("srv_1").unwrap_err().to_string(),
        "no other server can get the builds of docs's production and shop's production, which were deployed from a \
         folder (connect a bucket with `weft storage connect` and deploy them again, or deploy them from their \
         repositories): srv_1 keeps its apps"
    );
}

#[test]
fn a_drain_stops_at_an_app_deployed_from_a_folder_after_it_began() {
    let apps = live();
    let docs = apps.world.drain("srv_1").unwrap().moving.unwrap();
    apps.deployed("shop", None, Some(BuildEnd::Ready));
    apps.world.arrives(&docs);
    assert_eq!(
        (apps.world.where_is("docs"), apps.world.where_is("shop")),
        (docs.to.to_string(), "srv_1".into())
    );
    assert_eq!(apps.world.standing("srv_1"), Standing::Active, "it takes apps again");
    let said = format!("drain: stopped draining srv_1 ({ONE}, and takes apps again)");
    assert_eq!(apps.world.log().last(), Some(&said));
    assert!(!apps.world.step(), "and nothing goes on");
}

/// One read that fails is no answer: the drain neither ends nor books, and the next turn asks again.
#[test]
fn a_drain_waits_at_an_app_from_a_folder_while_the_bucket_connection_cannot_be_read() {
    let mut apps = live();
    apps.world.bucket = Some(true);
    let docs = apps.world.drain("srv_1").unwrap().moving.unwrap();
    apps.deployed("shop", None, Some(BuildEnd::Ready));
    apps.world.bucket = None;
    apps.world.arrives(&docs);
    let said = apps.world.log();
    assert!(!apps.world.step());
    assert_eq!((apps.world.standing("srv_1"), apps.world.log()), (Standing::Draining, said));
    assert_eq!(apps.world.where_is("shop"), "srv_1");
    apps.world.bucket = Some(true);
    assert!(apps.world.step(), "shop goes next");
    let moving = block_on(apps.world.servers.moving()).unwrap();
    assert!(moving.iter().any(|m| m.project.as_str() == "shop" && m.phase == MovePhase::Booked));
}

/// It is off already, or its move ends as it does today: the rest of the server can still be drained.
#[test]
fn an_app_that_is_leaving_already_refuses_no_drain() {
    let apps = live();
    assert!(apps.world.relieve("docs").is_some());
    apps.deployed("docs", None, Some(BuildEnd::Ready));
    assert_eq!(apps.world.drain("srv_1").unwrap().moving, None, "after docs's move");
    assert_eq!(apps.world.standing("srv_1"), Standing::Draining);
}

#[test]
fn what_refused_a_drain_before_is_said_first() {
    let apps = live();
    apps.deployed("docs", None, Some(BuildEnd::Ready));
    apps.world.connected("srv_2", 128);
    apps.world.connected("srv_3", 128);
    let refused = apps.world.drain("srv_1").unwrap_err();
    assert!(matches!(refused, MoveError::FitsNowhere { .. }), "{refused}");
}

#[test]
fn with_a_bucket_no_deployment_is_read_to_drain() {
    for (bucket, reads) in [(true, 0), (false, 3)] {
        let mut apps = live();
        apps.world.bucket = Some(bucket);
        let before = apps.world.deployments.times_read();
        apps.world.drain("srv_1").unwrap();
        let read = apps.world.deployments.times_read() - before;
        assert_eq!(read, reads, "both apps as it begins, and docs as it is booked");
    }
}
