//! Archives of uploaded folders that take long to pass between the control plane and Postgres: a statement that carries
//! one has time for its size, and still ends when its connection goes silent (decision 0244).

use std::time::Duration;

use tokio::time::Instant;
use weft_domain::upload::MOST_PACKED;
use weft_domain::{ProjectId, TeamId, Timestamp, Upload, UploadId, UploadPlace};
use weft_ports::UploadStore;
use weft_testkit::time_that_ran::Limit;

use crate::shares::Shares;
use crate::tests::{empty, run, smallest};
use crate::tests_idle_connections::{SOON, freed, hold_all, open_all};
use crate::tests_silent_connections::Silencer;
use crate::{PgStores, Times, Trouble};

const MB: u64 = 1024 * 1024;

/// An upload of `bytes` that `stores` waits for, and an archive that long.
async fn awaited(stores: &PgStores, bytes: u64) -> (Upload, Vec<u8>) {
    let upload = Upload {
        id: UploadId::parse("upl_1").unwrap(),
        team: TeamId::parse("team_a").unwrap(),
        project: ProjectId::parse("prj_shop").unwrap(),
        bytes,
        sha256: "0".repeat(64),
        place: UploadPlace::ControlPlane,
        arrived: false,
        deployed: None,
        created_at: Timestamp::from_millis(1_796_582_400_000),
    };
    assert!(stores.create(&upload).await.unwrap());
    (upload, vec![7; usize::try_from(bytes).unwrap()])
}

/// The largest there may be, over a line that needs longer for it than any other statement has.
#[test]
fn an_archive_that_takes_longer_than_a_silent_connection_is_given_is_kept_and_read() {
    run(async {
        // `gives_up` is also how long the way has to take a connection, which a busy machine may hold up for a moment. So
        // it is no shorter, and the way is slow enough that the archive still takes longer than any other statement has.
        let way = Silencer::slow(&empty().await, 25 * MB).await;
        let times = Times { gives_up: Duration::from_secs(3), ..Times::default() };
        let stores = PgStores::connect_timed(&way.url, Shares::default(), times).await.unwrap();
        let (Upload { team, id, .. }, archive) = awaited(&stores, MOST_PACKED).await;

        let asked = Instant::now();
        assert!(stores.hold(&team, &id, archive.clone()).await.unwrap());
        // ast-grep-ignore: test-limit-counts-a-halt -- at least this long, by the real clock.
        let long = asked.elapsed() > stores.pool.silence();
        assert!(long, "kept after {:?}: too soon", asked.elapsed());

        let asked = Instant::now();
        let read = stores.archive(&team, &id).await.unwrap();
        assert!(read == Some(archive), "another archive is read than was kept");
        // ast-grep-ignore: test-limit-counts-a-halt -- at least this long, by the real clock.
        let long = asked.elapsed() > stores.pool.silence();
        assert!(long, "read after {:?}: too soon", asked.elapsed());
    });
}

#[test]
fn only_a_statement_that_carries_much_has_longer_than_every_other() {
    run(async {
        let stores = PgStores::connect(&empty().await).await.unwrap();
        let others = Duration::from_millis(12_500);
        let largest = stores.pool.carrying(MOST_PACKED).silence();
        assert_eq!(largest, others + Duration::from_secs(200));
        // `FETCH_WITHIN` in `bins/agent/src/folder.rs`: the server's whole fetch, of which this is the first part.
        assert!(largest < Duration::from_secs(600) / 2, "the server that waits for it is gone by then");
        assert_eq!(stores.pool.carrying(4096).silence(), others);
        assert_eq!(stores.pool.silence(), others, "one that carries much changed the others");
    });
}

/// The connection of a call that sends the archive, or `reads` it, goes silent once part of it has passed.
async fn silent_half_way(reads: bool) {
    let way = Silencer::slow(&empty().await, MB / 2).await;
    let times = Times { gives_up: Duration::from_secs(2), ..Times::default() };
    let stores = PgStores::connect_timed(&way.url, smallest(), times).await.unwrap();
    let (Upload { team, id, .. }, archive) = awaited(&stores, MB).await;
    if reads {
        assert!(stores.hold(&team, &id, archive.clone()).await.unwrap());
    }
    open_all(&stores).await;
    let call = tokio::spawn({
        let stores = stores.clone();
        async move {
            if reads {
                stores.archive(&team, &id).await.map(drop)
            } else {
                stores.hold(&team, &id, archive).await.map(drop)
            }
        }
    });
    way.carries(MB / 4).await;
    let all = stores.shares.all();
    way.silence(all).await;
    let refused = Limit::of(SOON).wait_for(call).await.expect("the call hangs").unwrap();
    let error = refused.expect_err("a silent connection answered").to_string();
    assert_eq!(stores.trouble(&error), Trouble::ConnectionRefused, "{error}");

    // Its place is free once the ping had its time, before anybody asks for a place.
    freed(&stores, all - 1, times.gives_up).await;
    // Every place there is can be had at once, its own too, however late a new connection opens (#1210).
    way.stall_next();
    hold_all(&stores).await;
}

#[test]
fn a_sent_archive_whose_connection_goes_silent_half_way_is_refused_and_leaves_its_place_free() {
    run(silent_half_way(false));
}

#[test]
fn a_read_archive_whose_connection_goes_silent_half_way_is_refused_and_leaves_its_place_free() {
    run(silent_half_way(true));
}
