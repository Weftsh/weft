//! No move is booked for an app that has its only build on the server it would leave (`BooksWhatCanGo` and `DrainEnds`
//! in `specs/tla/UnroutedMoves.tla`).

use std::sync::Mutex;

use weft_domain::RevisionId;
use weft_domain::kept::KeptObject;

use super::*;
use crate::only_builds::{BuildsKept, InBucket, KeptBuilds, Says};

const ONE: &str = "no other server can get the build of shop's production, which was deployed from a folder (connect a \
                   bucket with `weft storage connect` and deploy it again, or deploy it from its repository): srv_1 \
                   keeps its apps";

const NOT_YET: &str = "the build of shop's production, which was deployed from a folder, is not in the team's bucket yet, \
                       so no other server can get it: srv_1 keeps its apps (try again in a few minutes, or deploy it \
                       again)";

/// A bucket that holds these builds, and what it was asked for.
#[derive(Debug, Default)]
struct Holds {
    held: Vec<RevisionId>,
    asked: Mutex<Vec<KeptObject>>,
}

impl KeptBuilds for Holds {
    fn hold<'a>(&'a self, builds: &'a [KeptObject]) -> Says<'a> {
        self.asked.lock().unwrap().extend_from_slice(builds);
        let is_held = |build: &KeptObject| matches!(build, KeptObject::Build { revision, .. } if self.held.contains(revision));
        let says = |build| if is_held(build) { InBucket::Held } else { InBucket::NotYet };
        Box::pin(std::future::ready(builds.iter().map(says).collect()))
    }
}

impl World {
    pub(in crate::moving::tests) fn builds(&self) -> BuildsKept<'_, MemoryDeployments> {
        BuildsKept { deployments: &self.deployments, bucket: &self.bucket }
    }

    fn relieve(&self, name: &str) -> Option<Move> {
        let (from, to, project) = (server("srv_1"), server("srv_3"), ProjectId::parse(name).unwrap());
        let production = EnvTarget::Production;
        let booked = block_on(self.moving().relieve(&from, &to, &project, production, &self.builds(), ""));
        booked.unwrap().map(|(moving, _)| moving)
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

/// Every two deployments of an app, each from a commit or a folder and ready, failed or still building, with a bucket that
/// holds their builds or does not yet, without one or with that not told, the app taken down or not: a drain and the
/// autoscaler book its move unless what is routed of it came from a folder and no bucket is known to hold it.
#[test]
fn a_move_is_booked_only_for_an_app_another_server_can_get_the_build_of() {
    let ends = [Some(BuildEnd::Ready), Some(failed()), None];
    let mut every = Vec::new();
    for commit in [Some("a"), None] {
        every.extend(ends.iter().map(|end| (commit, end.clone())));
    }
    let mut refused = 0;
    for (older, newer) in every.iter().flat_map(|older| every.iter().map(move |newer| (older, newer))) {
        let known = [InBucket::NoBucket, InBucket::NotYet, InBucket::Held, InBucket::Unknown];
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
            let only_here = bucket != InBucket::Held && live.is_some_and(|(commit, _)| commit.is_none());
            let case = format!("{older:?}, then {newer:?}, bucket: {bucket:?}, down: {down}");
            let drained = apps();
            let answer = drained.world.drain("srv_1");
            let said = match answer {
                Ok(_) => InBucket::Held,
                Err(MoveError::OnlyBuildsHere { .. }) => InBucket::NoBucket,
                Err(MoveError::BuildsNotInBucket { .. }) => InBucket::NotYet,
                Err(MoveError::BucketUnread) => InBucket::Unknown,
                Err(other) => panic!("{case}: {other}"),
            };
            assert_eq!(said, if only_here { bucket } else { InBucket::Held }, "no guess is said: {case}");
            let moving = block_on(drained.world.servers.moving()).unwrap();
            assert_eq!(moving.is_empty(), only_here, "{case}");
            let standing = if only_here { Standing::Active } else { Standing::Draining };
            assert_eq!(drained.world.standing("srv_1"), standing, "{case}");
            let relieved = apps();
            assert_eq!(relieved.world.relieve("docs").is_none(), only_here, "{case}");
            assert_eq!(
                relieved.world.log().is_empty(),
                only_here,
                "told of as it is booked, and only then: {case}"
            );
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

/// Neither a bucket that has not got the build yet nor one that cannot be asked is an answer for good: the drain neither
/// ends nor books, and the next turn asks again.
#[test]
fn a_drain_waits_at_an_app_from_a_folder_until_the_bucket_says_it_holds_the_build() {
    for until in [InBucket::NotYet, InBucket::Unknown] {
        let mut apps = live();
        apps.world.bucket = InBucket::Held;
        let docs = apps.world.drain("srv_1").unwrap().moving.unwrap();
        apps.deployed("shop", None, Some(BuildEnd::Ready));
        apps.world.bucket = until;
        apps.world.arrives(&docs);
        let said = apps.world.log();
        assert!(!apps.world.step(), "{until:?}");
        assert_eq!((apps.world.standing("srv_1"), apps.world.log()), (Standing::Draining, said), "{until:?}");
        assert_eq!(apps.world.where_is("shop"), "srv_1");
        apps.world.bucket = InBucket::Held;
        assert!(apps.world.step(), "shop goes next");
        let moving = block_on(apps.world.servers.moving()).unwrap();
        assert!(moving.iter().any(|m| m.project.as_str() == "shop" && m.phase == MovePhase::Booked));
    }
}

/// Whatever the bucket has: which build another server needs is not known.
#[test]
fn a_drain_is_refused_while_a_production_does_not_read_back_and_names_the_row() {
    for bucket in [InBucket::NoBucket, InBucket::Held, InBucket::Unknown] {
        let mut apps = live();
        apps.world.bucket = bucket;
        let shop = ProjectId::parse("shop").unwrap();
        apps.world.deployments.unread_alias(&shop, true);
        let refused = apps.world.drain("srv_1").unwrap_err().to_string();
        assert!(refused.contains("shop's production") && refused.contains("`aliases`"), "{refused}");
        assert!(!refused.contains("bucket"), "{refused}");
        assert_eq!((apps.world.standing("srv_1"), apps.world.log().len()), (Standing::Active, 0));
        assert_eq!(apps.world.relieve("shop"), None, "nor does the autoscaler book it");
        apps.world.deployments.unread_alias(&shop, false);
        assert!(apps.world.drain("srv_1").is_ok());
    }
}

/// The turn it is part of goes on, and a later one takes the drain up again.
#[test]
fn a_drain_under_way_waits_at_an_app_whose_production_does_not_read_back() {
    let apps = live();
    let docs = apps.world.drain("srv_1").unwrap().moving.unwrap();
    let shop = ProjectId::parse("shop").unwrap();
    apps.world.deployments.unread_alias(&shop, true);
    apps.world.arrives(&docs);
    let said = apps.world.log();
    assert!(!apps.world.step());
    assert_eq!((apps.world.standing("srv_1"), apps.world.log()), (Standing::Draining, said));
    assert_eq!(apps.world.where_is("shop"), "srv_1");
    apps.world.deployments.unread_alias(&shop, false);
    assert!(apps.world.step(), "shop goes next");
}

#[test]
fn a_store_that_does_not_answer_fails_a_drain_and_a_relief() {
    let apps = live();
    apps.world.deployments.fail_reads(true);
    let lost =
        |failed: MoveError| assert!(failed.to_string().contains("the connection was lost"), "{failed}");
    lost(apps.world.drain("srv_1").unwrap_err());
    let (from, to, docs) = (server("srv_1"), server("srv_3"), ProjectId::parse("docs").unwrap());
    let builds = apps.world.builds();
    let relieved = apps.world.moving();
    lost(block_on(relieved.relieve(&from, &to, &docs, EnvTarget::Production, &builds, "")).unwrap_err());
    assert!(block_on(apps.world.servers.moving()).unwrap().is_empty());
}

#[test]
fn a_drain_is_refused_as_a_whole_while_the_bucket_lacks_a_build_and_names_each_app() {
    let mut apps = live();
    apps.world.bucket = InBucket::NotYet;
    apps.deployed("shop", None, Some(BuildEnd::Ready));
    assert_eq!(apps.world.drain("srv_1").unwrap_err().to_string(), NOT_YET);
    apps.deployed("docs", None, Some(BuildEnd::Ready));
    assert_eq!(
        apps.world.drain("srv_1").unwrap_err().to_string(),
        "the builds of docs's production and shop's production, which were deployed from a folder, are not in the \
         team's bucket yet, so no other server can get them: srv_1 keeps its apps (try again in a few minutes, or \
         deploy them again)"
    );
    assert!(block_on(apps.world.servers.moving()).unwrap().is_empty());
    assert_eq!((apps.world.standing("srv_1"), apps.world.log().len()), (Standing::Active, 0));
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

/// Production serves one build and each branch's preview its own: all of them go where the app goes. What came from a commit
/// can be built anywhere.
#[test]
fn the_bucket_is_asked_for_each_routed_build_of_a_folder_and_for_no_other() {
    let apps = nothing_deployed();
    let project = ProjectId::parse("docs").unwrap();
    let ready = || Some(BuildEnd::Ready);
    apps.deployed_on("main", "docs", None, ready());
    let old = apps.deployed_on("one", "docs", None, ready());
    let one = apps.deployed_on("one", "docs", None, ready());
    let two = apps.deployed_on("two", "docs", None, ready());
    apps.deployed_on("three", "docs", Some("a"), ready());
    apps.deployed_on("four", "docs", None, Some(failed()));
    let asks = |held: &[&Revision]| {
        let bucket = Holds {
            held: held.iter().map(|revision| revision.id.clone()).collect(),
            asked: Mutex::default(),
        };
        let builds = BuildsKept { deployments: &apps.world.deployments, bucket: &bucket };
        let said = block_on(builds.elsewhere(&project, EnvTarget::Preview)).unwrap();
        (said, bucket.asked.into_inner().unwrap().len())
    };
    assert_eq!(asks(&[&one, &two]), (InBucket::Held, 2));
    assert_eq!(asks(&[&two]).0, InBucket::NotYet, "one of them would have nothing to run");
    assert_eq!(asks(&[&old, &two]).0, InBucket::NotYet, "nobody is served the older one");

    let commits = live();
    let bucket = Holds::default();
    let builds = BuildsKept { deployments: &commits.world.deployments, bucket: &bucket };
    let drained = block_on(commits.world.moving().drain("srv_1", "octocat", &builds)).unwrap();
    assert!(drained.moving.is_some());
    assert_eq!(*bucket.asked.lock().unwrap(), []);
}

/// What a bucket says each time it is asked, the last for good.
#[derive(Debug)]
struct SaysInTurn(Mutex<Vec<InBucket>>);

impl SaysInTurn {
    fn new(first: InBucket, then: InBucket) -> Self {
        Self(Mutex::new(vec![then, first]))
    }
}

impl KeptBuilds for SaysInTurn {
    fn hold<'a>(&'a self, builds: &'a [KeptObject]) -> Says<'a> {
        let mut turns = self.0.lock().unwrap();
        let says = if turns.len() > 1 { turns.pop() } else { turns.last().copied() };
        Box::pin(std::future::ready(vec![says.unwrap(); builds.len()]))
    }
}

/// The bucket is asked before the server drains, and again as its first move is booked. By then nothing refuses the drain:
/// whoever asked is told that it stands, and the first app goes at a later turn.
#[test]
fn a_drain_that_stands_is_not_refused_by_what_the_bucket_says_after() {
    for then in [InBucket::Unknown, InBucket::NotYet] {
        for cause in [MoveCause::Drain, MoveCause::Autoscaler] {
            let mut apps = nothing_deployed();
            apps.deployed("docs", None, Some(BuildEnd::Ready));
            apps.world.connected("srv_2", 4_096);
            let bucket = SaysInTurn::new(InBucket::Held, then);
            let builds = BuildsKept { deployments: &apps.world.deployments, bucket: &bucket };
            let drained = block_on(apps.world.moving().drain_for("srv_1", cause, "octocat", "", &builds));
            let drained = drained.unwrap_or_else(|refused| panic!("{then:?}, {cause:?}: {refused}"));
            assert_eq!((drained.apps > 0, drained.moving), (true, None), "{then:?}, {cause:?}");
            assert_eq!(drained.told.is_some(), cause == MoveCause::Autoscaler, "what the log says is kept");
            assert_eq!(apps.world.standing("srv_1"), Standing::Draining);
            assert!(block_on(apps.world.servers.moving()).unwrap().is_empty());
            apps.world.bucket = InBucket::Held;
            apps.world.step();
            assert_eq!(block_on(apps.world.servers.moving()).unwrap().len(), 1, "{then:?}, {cause:?}");
        }
    }
}
