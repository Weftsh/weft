//! The connections every store asks through (decision 0244). Most are handed out without being asked whether they are
//! still there, so whoever gets one waits only so long for its first answer: one whose other end went away without a
//! word would never give it. sqlx has no such limit and gives a pool none, so nothing here reaches the pool past this.

use std::cell::Cell;
use std::future::Future;
use std::io::ErrorKind;
use std::time::Duration;

use futures_util::future::BoxFuture;
use futures_util::stream::{self, BoxStream, TryStreamExt};
use sqlx::pool::PoolConnection;
use sqlx::postgres::{PgListener, PgQueryResult, PgRow, PgStatement, PgTypeInfo};
use sqlx::{
    Connection, Either, Error, Execute, Executor, PgConnection, PgPool, Postgres, SqlStr, Transaction,
};
use tokio::sync::{OwnedSemaphorePermit, oneshot};
use tokio::time::{sleep, timeout};

use crate::places;

/// How often a caller who waits for a connection looks whether one was given back.
const LOOKS_AGAIN: Duration = Duration::from_millis(5);

tokio::task_local! {
    /// Set while whoever takes a connection has it asked first, however short ago it was used.
    static ASKS_FIRST: ();
    /// Set while a connection is given back by one who waits only so long for that (`Connections::give_back`).
    static GIVES_BACK_IN_TIME: ();
    /// The connection `on_one_connection` has between two statements, once there was one.
    static IN_HAND: Cell<Option<InHand>>;
}

/// Runs `work`, which asks the database one thing after another, on one connection from its first statement to its last,
/// and ends once that one is back in the pool, or closed. So whoever lets only so many of these run at once takes no more
/// connections than that, at any moment. Without this each statement has a connection of its own, and the one before may
/// still be on its way back. A transaction a store begins by itself (`Connections::begin`) takes the connection along.
pub async fn on_one_connection<T>(work: impl Future<Output = T>) -> T {
    let all = async {
        let came_to = work.await;
        if let Some(last) = IN_HAND.with(Cell::take) {
            last.back().await;
        }
        came_to
    };
    IN_HAND.scope(Cell::new(None), all).await
}

/// A connection somebody asks through, to be given back with `Connections::give_back`.
#[derive(Debug)]
// ast-grep-ignore: pool-asked-in-a-transaction -- whoever has this asks everything through it, or gives it back first
pub(crate) struct InHand {
    connection: PoolConnection<Postgres>,
    /// Whether a transaction was begun on it.
    begun: bool,
    /// Whether all it was asked was answered: one that was not is given back before anything else is asked.
    pub(crate) sound: bool,
    /// How long it may take to go back.
    within: Duration,
    /// Its place, where it is asked for in a share. Last, so that it is free after the connection.
    place: Option<OwnedSemaphorePermit>,
}

impl InHand {
    pub(crate) fn has_a_place(&self) -> bool {
        self.place.is_some()
    }

    /// What `prepared_at_rest` asks through while nobody else does.
    pub(crate) fn connection(&mut self) -> &mut PgConnection {
        &mut self.connection
    }

    /// Closes it, in a task of its own. The pool opens another where it then has fewer than it keeps.
    pub(crate) fn close(mut self) {
        self.connection.close_on_drop();
    }

    /// Gives it back to the pool. sqlx pings it once, and here is the limit that ping has not. One that is silent past it
    /// is closed. After a transaction it is asked twice, the first time by the pool's `after_release`.
    pub(crate) fn back(mut self) -> impl Future<Output = ()> + Send + 'static {
        // From here on its place is free as soon as this is dropped.
        let back = self.connection.return_to_pool();
        async move {
            let back = async {
                match self.begun {
                    true => back.await,
                    false => GIVES_BACK_IN_TIME.scope((), back).await,
                }
            };
            if timeout(self.within, back).await.is_err() {
                tracing::warn!("a connection to the database was not given back in time, and is closed");
            }
            // Only now: as what is left of it goes, sqlx opens another where the pool has fewer than it keeps, and has
            // all the time it needs for that.
            drop(self.connection);
            drop(self.place);
        }
    }
}

/// Whether whoever takes a connection now has it asked first.
pub(crate) fn asks_first() -> bool {
    ASKS_FIRST.try_with(|()| ()).is_ok()
}

/// Whether the connection given back now is closed by who gives it back, if it does not answer sqlx's own ping in time.
pub(crate) fn gives_back_in_time() -> bool {
    GIVES_BACK_IN_TIME.try_with(|()| ()).is_ok()
}

/// How long a connection has to answer a ping, where whoever waits is to have time for another.
pub(crate) fn ping_within(gives_up: Duration) -> Duration {
    gives_up / 4
}

/// `answer`, or the error of a lost connection when it takes longer than `within`.
pub(crate) async fn answered<T>(
    within: Duration,
    answer: impl Future<Output = Result<T, Error>>,
) -> Result<T, Error> {
    let answer = timeout(within, answer).await;
    answer.unwrap_or_else(|_| Err(Error::Io(ErrorKind::TimedOut.into())))
}

/// The slowest way to the database worth waiting on, in bytes a second. The largest archive has 200 seconds at it, so
/// its server, which gives the whole fetch ten minutes, has most of them left.
const SLOWEST: u64 = 512 * 1024;

#[derive(Debug, Clone)]
pub(crate) struct Connections {
    pool: PgPool,
    /// How long a call waits for a connection, and for a lock in Postgres.
    gives_up: Duration,
    /// How long a statement may take to carry what it holds, beside its answer: nothing, but for one that is large.
    carries: Duration,
}

impl Connections {
    pub(crate) fn new(pool: PgPool, gives_up: Duration) -> Self {
        #[cfg(test)]
        assert!(gives_up >= Duration::from_secs(1), "a busy machine may take longer to open a connection");
        Self { pool, gives_up, carries: Duration::ZERO }
    }

    /// The same connections, for a statement that sends or reads `bytes`: nothing is answered before all of them have
    /// passed, so it has time for them too.
    pub(crate) fn carrying(&self, bytes: u64) -> Self {
        Self { carries: Duration::from_secs(bytes / SLOWEST), ..self.clone() }
    }

    /// A transaction on a connection that has answered: what silences it later is met as it would be with a ping
    /// before.
    pub(crate) async fn begin(&self) -> Result<Transaction<'static, Postgres>, Error> {
        let InHand { connection, place, .. } = self.acquire().await?;
        let begun = answered(self.gives_up, Transaction::begin(connection, None)).await?;
        places::leave(place);
        Ok(begun)
    }

    /// Runs `work` in a transaction on one connection, and gives that one back: `on_one_connection` has it for what comes
    /// next. `work` ends the transaction itself, and asks everything through it: a store never has the connection.
    pub(crate) async fn in_transaction<T, E>(
        &self,
        work: impl AsyncFnOnce(Transaction<'_, Postgres>) -> Result<T, E>,
    ) -> Result<Result<T, E>, Error> {
        let mut lent = self.acquire().await?;
        lent.begun = true;
        let done = match answered(self.gives_up, Connection::begin(&mut *lent.connection)).await {
            Ok(tx) => Ok(work(tx).await),
            Err(error) => Err(error),
        };
        self.give_back(lent, matches!(done, Ok(Ok(_))));
        done
    }

    /// One to ask through: in `on_one_connection` the one it has, unless that one failed, and in `in_places` too.
    async fn acquire(&self) -> Result<InHand, Error> {
        match IN_HAND.try_with(Cell::take).ok().flatten() {
            Some(lent) if lent.sound => return Ok(lent),
            Some(failed) => failed.back().await,
            None => {}
        }
        if let Some(lent) = places::in_hand() {
            return Ok(lent);
        }
        let place = places::next().await;
        let connection = self.one_of_the_pool().await?;
        Ok(InHand { connection, begun: false, sound: true, within: ping_within(self.gives_up), place })
    }

    /// One of the pool's. Where none is idle, whichever is first: one that is given back, which takes a trip or two, or
    /// another, which takes many to open (decision 0268). That one is opened in a task of its own, so that it is there for
    /// the next call if this one no longer needs it.
    async fn one_of_the_pool(&self) -> Result<PoolConnection<Postgres>, Error> {
        if self.pool.num_idle() > 0 {
            return self.pool.acquire().await;
        }
        let (hands, mut opened) = oneshot::channel();
        let pool = self.pool.clone();
        // Its caller waits for it, or is answered already: it opens one connection, within the pool's limit, and ends.
        // ast-grep-ignore: task-nobody-holds
        tokio::spawn(async move { hands.send(pool.acquire().await) });
        loop {
            tokio::select! {
                opened = &mut opened => return opened.unwrap_or(Err(Error::WorkerCrashed)),
                // It was asked just now, as it was given back.
                () = sleep(LOOKS_AGAIN) => if let Some(back) = self.pool.try_acquire() {
                    return Ok(back);
                }
            }
        }
    }

    /// Gives `lent` back, `sound` if all it was asked was answered, in a task of its own: whoever asked does not wait for
    /// it. `on_one_connection` has it for its next statement instead, and so has `in_places`.
    fn give_back(&self, mut lent: InHand, sound: bool) {
        lent.sound = sound;
        let mut lent = Some(lent);
        // One there already would be of two statements asked at once: it goes back as this one would have.
        let _ = IN_HAND.try_with(|in_hand| lent = in_hand.replace(lent.take()));
        if let Some(lent) = lent.and_then(places::keep) {
            // It ends by itself, within the limit.
            // ast-grep-ignore: task-nobody-holds
            tokio::spawn(lent.back());
        }
    }

    /// One that listens on `channel`. It waits for news without a limit and connects again by itself, so what it does
    /// goes through `hear`.
    pub(crate) async fn listen(&self, channel: &str) -> Result<PgListener, Error> {
        let listens = async {
            let mut listener = PgListener::connect_with(&self.pool).await?;
            listener.listen(channel).await?;
            Ok(listener)
        };
        ASKS_FIRST.scope((), listens).await
    }

    /// The next news of `listener`, or none where it had to connect again, which it does on a connection that was asked
    /// first.
    pub(crate) async fn hear(listener: &mut PgListener) -> Result<Option<String>, Error> {
        let news = ASKS_FIRST.scope((), listener.try_recv()).await?;
        Ok(news.map(|news| news.payload().to_owned()))
    }

    /// How many are idle.
    pub(crate) fn idle(&self) -> usize {
        self.pool.num_idle()
    }

    /// The one idle longest, unasked whether it is still there, if there is one: nobody waits for another here.
    pub(crate) fn take_idle(&self) -> Option<InHand> {
        let connection = self.pool.try_acquire()?;
        Some(InHand { connection, begun: false, sound: true, within: self.pings_within(), place: None })
    }

    /// How long one of these has to answer a ping.
    pub(crate) fn pings_within(&self) -> Duration {
        ping_within(self.gives_up)
    }

    /// How many are open.
    pub(crate) fn size(&self) -> u32 {
        self.pool.size()
    }

    /// Those to the database at `url`, for a test that is there before its migrations are.
    #[cfg(test)]
    pub(crate) async fn to(url: &str) -> Self {
        Self::new(PgPool::connect(url).await.unwrap(), Duration::from_secs(10))
    }

    /// The pool itself, for a test to hold its connections or look at them.
    #[cfg(test)]
    pub(crate) fn pool(&self) -> &PgPool {
        &self.pool
    }

    /// How long one statement's caller waits without a word: longer than Postgres lets it wait for a lock, so that
    /// Postgres is the one to say so, and with time for what it carries. One that is still at work then ends all the
    /// same, and its caller is not told.
    pub(crate) fn silence(&self) -> Duration {
        self.gives_up + self.gives_up / 4 + self.carries
    }
}

/// One statement on a connection of its own, as a pool runs it.
impl<'c> Executor<'c> for &'c Connections {
    type Database = Postgres;

    /// The rows are read whole before the first is handed on, so the limit is on the database alone and never on what
    /// the caller does between two of them. No store reads more than it keeps.
    fn fetch_many<'e, 'q: 'e, E>(self, query: E) -> BoxStream<'e, Result<Either<PgQueryResult, PgRow>, Error>>
    where
        'c: 'e,
        E: 'q + Execute<'q, Postgres>,
    {
        let read = async move {
            let mut lent = self.acquire().await?;
            let read = async {
                let mut answers = lent.connection.fetch_many(query);
                let mut read = Vec::new();
                while let Some(answer) = answered(self.silence(), answers.try_next()).await? {
                    read.push(Ok(answer));
                }
                Ok::<_, Error>(read)
            };
            let read = read.await;
            self.give_back(lent, read.is_ok());
            read.map(stream::iter)
        };
        Box::pin(stream::once(read).try_flatten())
    }

    fn fetch_optional<'e, 'q: 'e, E>(self, query: E) -> BoxFuture<'e, Result<Option<PgRow>, Error>>
    where
        'c: 'e,
        E: 'q + Execute<'q, Postgres>,
    {
        Box::pin(async move {
            let mut lent = self.acquire().await?;
            let answer = answered(self.silence(), lent.connection.fetch_optional(query)).await;
            self.give_back(lent, answer.is_ok());
            answer
        })
    }

    fn prepare_with<'e>(
        self,
        sql: SqlStr,
        parameters: &'e [PgTypeInfo],
    ) -> BoxFuture<'e, Result<PgStatement, Error>>
    where
        'c: 'e,
    {
        Box::pin(async move {
            let mut lent = self.acquire().await?;
            let answer = answered(self.silence(), lent.connection.prepare_with(sql, parameters)).await;
            self.give_back(lent, answer.is_ok());
            answer
        })
    }
}

#[cfg(test)]
#[path = "connections_tests.rs"]
pub(crate) mod tests;
