//! The connections every store asks through (decision 0244). Most are handed out without being asked whether they are
//! still there, so whoever gets one waits only so long for its first answer: one whose other end went away without a
//! word would never give it. sqlx has no such limit and gives a pool none, so nothing here reaches the pool past this.

use std::future::Future;
use std::io::ErrorKind;
use std::time::Duration;

use futures_util::future::BoxFuture;
use futures_util::stream::{self, BoxStream, TryStreamExt};
use sqlx::pool::PoolConnection;
use sqlx::postgres::{PgListener, PgQueryResult, PgRow, PgStatement, PgTypeInfo};
use sqlx::{Either, Error, Execute, Executor, PgPool, Postgres, SqlStr, Transaction};
use tokio::sync::oneshot;
use tokio::time::{sleep, timeout};

/// How often a caller who waits for a connection looks whether one was given back.
const LOOKS_AGAIN: Duration = Duration::from_millis(5);

tokio::task_local! {
    /// Set while whoever takes a connection has it asked first, however short ago it was used.
    static ASKS_FIRST: ();
    /// Set while a connection is given back by one who waits only so long for that (`Connections::give_back`).
    static GIVES_BACK_IN_TIME: ();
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
        let connection = self.acquire().await?;
        answered(self.gives_up, Transaction::begin(connection, None)).await
    }

    /// One to ask through. Where none is idle, whichever is first: one that is given back, which takes a trip or two, or
    /// another, which takes many to open (decision 0268). That one is opened in a task of its own, so that it is there for
    /// the next call if this one no longer needs it.
    async fn acquire(&self) -> Result<PoolConnection<Postgres>, Error> {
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

    /// Gives `connection` back after a statement by itself, in a task of its own: whoever asked does not wait for it.
    /// sqlx pings it once, and here is the limit that ping has not. One that is silent past it is closed.
    fn give_back(&self, mut connection: PoolConnection<Postgres>) {
        // From here on its place is free as soon as this is dropped.
        let back = connection.return_to_pool();
        let within = ping_within(self.gives_up);
        // It ends by itself, within the limit.
        // ast-grep-ignore: task-nobody-holds
        tokio::spawn(async move {
            if timeout(within, GIVES_BACK_IN_TIME.scope((), back)).await.is_err() {
                tracing::warn!("a connection to the database was not given back in time, and is closed");
            }
            // Only now: as what is left of it goes, sqlx opens another where the pool has fewer than it keeps, and has
            // all the time it needs for that.
            drop(connection);
        });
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
            let mut connection = self.acquire().await?;
            let read = async {
                let mut answers = connection.fetch_many(query);
                let mut read = Vec::new();
                while let Some(answer) = answered(self.silence(), answers.try_next()).await? {
                    read.push(Ok(answer));
                }
                Ok::<_, Error>(read)
            };
            let read = read.await;
            self.give_back(connection);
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
            let mut connection = self.acquire().await?;
            let answer = answered(self.silence(), connection.fetch_optional(query)).await;
            self.give_back(connection);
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
            let mut connection = self.acquire().await?;
            let answer = answered(self.silence(), connection.prepare_with(sql, parameters)).await;
            self.give_back(connection);
            answer
        })
    }
}
