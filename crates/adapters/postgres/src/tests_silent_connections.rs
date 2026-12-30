//! Connections whose other end is gone without a word, as when a database fails over or a network between forgets them:
//! what is sent on one is never answered, nor refused (decision 0244).

use std::collections::BTreeSet;
use std::future::pending;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use sqlx::{Connection, PgConnection};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::tcp::{ReadHalf, WriteHalf};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::watch;
use tokio::time::{sleep, timeout};
use weft_domain::TeamId;
use weft_ports::{ChangeFeed, Heard};
use weft_testkit::time_that_ran::Limit;

use crate::shares::Shares;
use crate::tests::{empty, run};
use crate::tests_idle_connections::{SOON, beside, freed, open_all, quiet, quiet_beside, read};
use crate::{PgStores, Times};

/// What a connection is asked with whether it is still there: a `Sync` by itself.
const PING: &[u8] = b"S\0\0\0\x04";

/// A way to a database on which the first so many open connections can be made to go silent. Those made after them pass.
pub(crate) struct Silencer {
    pub(crate) url: String,
    /// How many of the connections ever made are silent, from the first on.
    first: watch::Sender<usize>,
    /// How many of the first go silent at their next ping, which is not passed on.
    at_ping: watch::Sender<usize>,
    /// The connections on which something may still pass.
    pass: watch::Receiver<BTreeSet<usize>>,
    /// How many bytes it has carried, both ways together.
    carried: watch::Receiver<u64>,
    /// Whether the next connection made is never answered.
    stalls: Arc<AtomicBool>,
}

impl Silencer {
    async fn before(url: &str) -> Self {
        Self::slow(url, u64::MAX).await
    }

    /// One that carries no more than `pace` bytes a second each way on a connection.
    pub(crate) async fn slow(url: &str, pace: u64) -> Self {
        let (base, name) = url.rsplit_once('/').unwrap();
        let (user, server) = base.rsplit_once('@').unwrap();
        let server = server.to_owned();
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let through = format!("{user}@{}/{name}", listener.local_addr().unwrap());
        let (first, silent) = watch::channel(0);
        let (at_ping, pinged) = watch::channel(0);
        let (passes, pass) = watch::channel(BTreeSet::new());
        let (carries, carried) = watch::channel(0);
        let stalls = Arc::<AtomicBool>::default();
        let stalled = Arc::clone(&stalls);
        tokio::spawn(async move {
            let (mut made, mut never_answered) = (0, Vec::new());
            while let Ok((mut theirs, _)) = listener.accept().await {
                if stalled.swap(false, Ordering::Relaxed) {
                    never_answered.push(theirs);
                    continue;
                }
                let mut postgres = TcpStream::connect(&server).await.unwrap();
                let (number, mut silent, passes) = (made, silent.clone(), passes.clone());
                let (carries, pinged) = (carries.clone(), pinged.clone());
                made += 1;
                passes.send_modify(|pass| {
                    pass.insert(number);
                });
                tokio::spawn(async move {
                    let ended = tokio::select! {
                        () = carry(&mut theirs, &mut postgres, pace, &carries, || number < *pinged.borrow()) => true,
                        _ = silent.wait_for(|first| number < *first) => false,
                    };
                    passes.send_modify(|pass| {
                        pass.remove(&number);
                    });
                    if ended {
                        return;
                    }
                    // Both ends stay open, and nothing passes.
                    pending::<()>().await;
                    drop((theirs, postgres));
                });
            }
        });
        Self { url: through, first, at_ping, pass, carried, stalls }
    }

    /// Whoever makes the next connection gives up on it, as on one that a busy machine opens too late for them.
    pub(crate) fn stall_next(&self) {
        self.stalls.store(true, Ordering::Relaxed);
    }

    /// Returns once it has carried `bytes` more than it had.
    pub(crate) async fn carries(&self, bytes: u64) {
        let mut carried = self.carried.clone();
        let until = *carried.borrow() + bytes;
        let carries = async { carried.wait_for(|carried| *carried >= until).await.map(drop) };
        Limit::of(SOON).wait_for(carries).await.expect("nothing is carried").unwrap();
    }

    /// Silences each that is open now at its next ping, and returns how many were made until now, those that are gone too.
    fn silence_at_ping(&self) -> usize {
        let made = self.pass.borrow().last().map_or(0, |last| last + 1);
        self.at_ping.send(made).unwrap();
        made
    }

    /// Silences the first so many of those that are open, and returns once nothing passes on them any more: a ping sent
    /// after it is never answered.
    pub(crate) async fn silence(&self, many: u32) {
        let open: Vec<_> = self.pass.borrow().iter().copied().take(many as usize).collect();
        assert_eq!(open.len(), many as usize, "fewer are open than are to go silent");
        self.silence_first_made(open.last().map_or(0, |last| last + 1)).await;
    }

    /// As `silence`, for the first so many ever made, whether they are still open or not.
    async fn silence_first_made(&self, first: usize) {
        self.first.send(first).unwrap();
        let silent =
            async { self.pass.clone().wait_for(|pass| pass.range(..first).next().is_none()).await.map(drop) };
        Limit::of(SOON).wait_for(silent).await.expect("a connection did not go silent").unwrap();
    }
}

/// Carries what either end sends to the other, until one of them ends. A ping is kept from Postgres, and all that would
/// follow it, once `silent_at_ping`.
async fn carry(
    theirs: &mut TcpStream,
    postgres: &mut TcpStream,
    pace: u64,
    carries: &watch::Sender<u64>,
    silent_at_ping: impl Fn() -> bool,
) {
    let (from_theirs, to_theirs) = theirs.split();
    let (from_postgres, to_postgres) = postgres.split();
    tokio::select! {
        () = one_way(from_theirs, to_postgres, pace, carries, silent_at_ping) => {}
        () = one_way(from_postgres, to_theirs, pace, carries, || false) => {}
    }
}

async fn one_way(
    mut from: ReadHalf<'_>,
    mut to: WriteHalf<'_>,
    pace: u64,
    carries: &watch::Sender<u64>,
    silent_at_ping: impl Fn() -> bool,
) {
    let mut piece = vec![0; 256 * 1024];
    while let Ok(read @ 1..) = from.read(&mut piece).await {
        if piece[..read] == *PING && silent_at_ping() {
            return pending().await;
        }
        if to.write_all(&piece[..read]).await.is_err() {
            return;
        }
        carries.send_modify(|carried| *carried += read as u64);
        let takes = Duration::from_micros(read as u64 * 1_000_000 / pace);
        if !takes.is_zero() {
            sleep(takes).await;
        }
    }
}

/// A pool may give a connection up while it starts and open another: the one that is gone counts for none.
#[test]
fn so_many_of_the_open_connections_go_silent_whatever_was_closed_before() {
    run(async {
        let way = Silencer::before(&empty().await).await;
        let gone = PgConnection::connect(&way.url).await.unwrap();
        gone.close().await.unwrap();
        let ended = async { way.pass.clone().wait_for(BTreeSet::is_empty).await.map(drop) };
        Limit::of(SOON).wait_for(ended).await.expect("a closed connection stays open").unwrap();
        let mut first = PgConnection::connect(&way.url).await.unwrap();
        let mut second = PgConnection::connect(&way.url).await.unwrap();
        way.silence(1).await;
        // ast-grep-ignore: test-limit-counts-a-halt -- a moment in which nothing may come.
        let asked = timeout(Duration::from_millis(500), first.ping()).await;
        assert!(asked.is_err(), "the first of the open ones answered: {asked:?}");
        Limit::of(SOON).wait_for(second.ping()).await.expect("the second went silent too").unwrap();
    });
}

#[test]
fn a_connection_that_stopped_answering_is_replaced_while_its_caller_still_waits() {
    run(async {
        let way = Silencer::before(&empty().await).await;
        let times = Times {
            gives_up: Duration::from_secs(4),
            trusted: Duration::from_millis(100),
            ..Times::default()
        };
        let stores = PgStores::connect_timed(&way.url, Shares::default(), times).await.unwrap();
        quiet(&stores, stores.shares.kept()).await;
        way.silence(stores.shares.kept()).await;
        sleep(times.trusted * 2).await;
        assert_eq!(read(&stores).await.unwrap(), 1);
    });
}

/// Every connection there may be was used just before, so none is asked first: whoever gets one is refused while they
/// still wait, its place is free again soon after, and nobody else meets it.
#[test]
fn a_call_on_a_connection_that_just_went_silent_is_refused_in_time_and_the_next_is_answered() {
    run(async {
        for begins in [false, true] {
            let way = Silencer::before(&empty().await).await;
            let times = Times { gives_up: Duration::from_secs(2), ..Times::default() };
            let stores = PgStores::connect_timed(&way.url, Shares::default(), times).await.unwrap();
            let all = stores.shares.all();
            open_all(&stores).await;
            way.silence(all).await;
            let limit = Limit::of(times.gives_up * 2);
            let calls: Vec<_> = (0..all)
                .map(|_| {
                    let stores = stores.clone();
                    tokio::spawn(async move {
                        if begins {
                            stores.pool.begin().await.map(drop)
                        } else {
                            read(&stores).await.map(drop)
                        }
                    })
                })
                .collect();
            for call in calls {
                let refused = Limit::of(SOON).wait_for(call).await.expect("a call hangs").unwrap();
                let error = refused.expect_err("a silent connection answered").to_string();
                assert_eq!(stores.trouble(&error), crate::Trouble::ConnectionRefused, "{error}");
            }
            assert!(!limit.is_over(), "refused after {:?}", limit.ran());
            // A place is free in time. How long another connection takes to open is the machine's to say.
            freed(&stores, all - 1, times.gives_up).await;
            quiet(&stores, stores.shares.kept()).await;
            for _ in 0..all * 2 {
                assert_eq!(read(&stores).await.unwrap(), 1);
            }
        }
    });
}

/// Whoever leaves before the answer gives back a connection that will not answer the ping either.
#[test]
fn a_caller_who_leaves_a_silent_connection_leaves_its_place_free() {
    run(async {
        let way = Silencer::before(&empty().await).await;
        let times = Times { gives_up: Duration::from_secs(2), ..Times::default() };
        let stores = PgStores::connect_timed(&way.url, Shares::default(), times).await.unwrap();
        let all = stores.shares.all();
        open_all(&stores).await;
        way.silence(all).await;
        let mut held = Vec::new();
        for _ in 0..all {
            held.push(stores.pool.pool().acquire().await.unwrap());
        }
        drop(held);
        freed(&stores, all - 1, times.gives_up).await;
        quiet(&stores, stores.shares.kept()).await;
        assert_eq!(read(&stores).await.unwrap(), 1);
    });
}

/// Its caller has the answer by then, and nobody else gets the connection: its place is free as soon as it would be had
/// it been silent before, and the pool opens another by itself where it now has fewer than it keeps.
#[test]
fn a_connection_that_goes_silent_between_an_answer_and_its_ping_is_replaced() {
    run(async {
        let way = Silencer::before(&empty().await).await;
        let times = Times { gives_up: Duration::from_secs(8), ..Times::default() };
        let stores = PgStores::connect_timed(&way.url, Shares::default(), times).await.unwrap();
        let kept = stores.shares.kept();
        quiet(&stores, kept).await;
        let opened = stores.pool.size();
        let made = way.silence_at_ping();
        let (answers, replaces) = (Limit::of(times.gives_up / 4), Limit::of(times.gives_up));
        for _ in 0..opened {
            assert_eq!(read(&stores).await.unwrap(), 1);
        }
        assert!(!answers.is_over(), "answered after {:?}: with the ping", answers.ran());
        assert_eq!(stores.pool.pool().num_idle(), 0, "a connection that did not answer is handed out again");

        // Nobody asks for one from here on.
        quiet(&stores, kept).await;
        assert!(!replaces.is_over(), "replaced after {:?}", replaces.ran());
        way.silence_first_made(made).await;
        for _ in 0..stores.shares.all() {
            assert_eq!(read(&stores).await.unwrap(), 1);
        }
    });
}

/// The one connection there is to have is left with most of an answer still on its way.
#[test]
fn a_caller_who_leaves_in_the_middle_of_an_answer_leaves_none_of_it_to_the_next() {
    run(async {
        const LONG: u64 = 512 * 1024;
        let way = Silencer::slow(&empty().await, LONG).await;
        let stores = PgStores::connect_timed(&way.url, Shares::default(), Times::default()).await.unwrap();
        open_all(&stores).await;
        let mut held = Vec::new();
        for _ in 1..stores.shares.all() {
            held.push(stores.pool.pool().acquire().await.unwrap());
        }
        for number in 0..3 {
            let long =
                sqlx::query_scalar::<_, String>("SELECT repeat('x', 1024) FROM generate_series(1, $1)");
            let long = long.bind(i32::try_from(LONG / 1024).unwrap()).fetch_all(&stores.pool);
            tokio::select! {
                _ = long => panic!("the answer was there before its caller left"),
                () = way.carries(LONG / 4) => {}
            }
            let next = sqlx::query_scalar::<_, i32>("SELECT $1").bind(number).fetch_all(&stores.pool);
            assert_eq!(next.await.unwrap(), [number]);
        }
    });
}

/// What `stores` hears of changes, from when it listens and for as long as the test runs.
async fn listening(stores: &PgStores) -> Arc<Mutex<Vec<Heard>>> {
    let heard = Arc::<Mutex<Vec<Heard>>>::default();
    let kept = Arc::clone(&heard);
    let feed = stores.change_feed();
    let listens = feed.listen(Arc::new(move |news| kept.lock().unwrap().push(news)));
    let listens = Limit::of(SOON).wait_for(listens).await.expect("it hangs as it starts").unwrap();
    tokio::spawn(listens);
    heard
}

async fn hears(heard: &Mutex<Vec<Heard>>, news: &Heard) {
    let hears = async {
        while !heard.lock().unwrap().contains(news) {
            sleep(Duration::from_millis(5)).await;
        }
    };
    Limit::of(SOON).wait_for(hears).await.unwrap_or_else(|_| panic!("never heard {news:?}"));
}

/// The listener's own statements have no limit, so it is given no connection that was not just asked.
#[test]
fn whoever_starts_to_listen_is_given_no_silent_connection() {
    run(async {
        let way = Silencer::before(&empty().await).await;
        let times = Times { gives_up: Duration::from_secs(2), ..Times::default() };
        let stores = PgStores::connect_timed(&way.url, Shares::default(), times).await.unwrap();
        quiet(&stores, stores.shares.kept()).await;
        way.silence(2).await;
        listening(&stores).await;
    });
}

/// As above, where the connection it had is cut.
#[test]
fn whoever_listens_again_is_given_no_silent_connection() {
    run(async {
        let url = empty().await;
        let way = Silencer::before(&url).await;
        // Also how long the way has to take a connection, which a busy machine may hold up for a moment.
        let times = Times { gives_up: Duration::from_secs(4), ..Times::default() };
        let stores = PgStores::connect_timed(&way.url, Shares::default(), times).await.unwrap();
        quiet(&stores, stores.shares.kept()).await;
        let others = stores.shares.all() - 1;
        let mut held = Vec::new();
        for _ in 0..others {
            held.push(stores.pool.pool().acquire().await.unwrap());
        }
        // It listens on the newest, since every other is in use.
        let heard = listening(&stores).await;
        drop(held);
        quiet_beside(&stores, 1, others).await;
        way.silence(others).await;
        let (admin, name) = beside(&url).await;
        let listens = "SELECT count(pg_terminate_backend(pid)) FROM pg_stat_activity \
                       WHERE datname = $1 AND query LIKE 'LISTEN%'";
        let cut: i64 = sqlx::query_scalar(listens).bind(&name).fetch_one(&admin).await.unwrap();
        assert_eq!(cut, 1);
        hears(&heard, &Heard::Everyone).await;

        // It listens again, whatever it takes until the silent ones are gone.
        let told = Heard::Team(TeamId::parse("team_shop").unwrap());
        let told_by = sqlx::PgPool::connect(&url).await.unwrap();
        let tells = async {
            loop {
                let tell = sqlx::query("SELECT pg_notify($1, 'team_shop')").bind(crate::changes::CHANNEL);
                tell.execute(&told_by).await.unwrap();
                sleep(Duration::from_millis(50)).await;
            }
        };
        tokio::select! {
            () = tells => {}
            () = hears(&heard, &told) => {}
        }
    });
}
