//! A relay between a control plane and its Postgres that reads Postgres's own message framing and counts each time the
//! control plane sends something and waits for the answer. It passes every byte on as it came, and at once, but for
//! `Relay::late` and `Relay::slow`.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use tokio::io::{AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::tcp::{OwnedReadHalf, OwnedWriteHalf};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::watch;
use tokio::time::timeout;

/// The one start-up message each connection sends, by its protocol number; what comes before it only asks for encryption.
const STARTUP: i32 = 3 << 16;

/// The statement a pool's connection runs first and last as it is opened. Neither it nor what comes between is a call's:
/// the pool opens some by itself, and hands none out before.
const OPENING: &str = "SELECT set_config('lock_timeout', $1, false)";

/// How often a connection is asked as it is given back after a transaction, or by the pool that opened it: by the
/// adapter, which waits only so long for the answer, and by sqlx itself, which has no limit (decision 0244).
pub(super) const GIVEN_BACK_WITH: u8 = 2;

/// The same after a statement by itself: by sqlx alone, and the adapter limits how long that takes.
pub(super) const AFTER_A_STATEMENT: u8 = 1;

/// Runs these tests with a throwaway Postgres that has every option they need: what a message ends with where one is
/// missing, to be copied as it is.
pub(super) const WITH_POSTGRES: &str =
    "tools/factory/gates.sh --database cargo nextest run -p weft-control-plane database_trips_tests::";

/// What the control plane sent and waited for.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Trip {
    /// A statement prepared, by its first words: what a connection does once for each.
    Prepared(String),
    /// A statement run, a `BEGIN` or a `COMMIT`, by its first words.
    Ran(String),
    /// Something else, such as a statement the connection forgets.
    Other,
}

/// What was counted since it was last taken.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub(super) struct Counted {
    pub(super) trips: Vec<Trip>,
    /// A connection that a call has had asked whether it is still there: a `Sync` with nothing before it. The pool may
    /// open one beside a call that then needs it no more, whose pings are no call's.
    pub(super) pings: usize,
}

impl Counted {
    pub(super) fn prepares(&self) -> bool {
        self.trips.iter().any(|trip| matches!(trip, Trip::Prepared(_)))
    }
}

/// Where the connections are, from the relay's start on: `take` leaves it as it is.
#[derive(Debug, Default)]
struct Lent {
    /// How many connections a caller has, and the most that were out at any moment.
    out: usize,
    most: usize,
    /// The pings of those that no caller had.
    unused: usize,
    /// The most trips that one caller made on a connection before it was given back, its pings among them.
    longest: usize,
}

/// What one connection sent since it last waited, and the statements it has prepared.
#[derive(Default)]
struct Connection {
    statements: HashMap<Vec<u8>, String>,
    said: Option<Trip>,
    /// How often it is still to run `OPENING` until it is open.
    opening: u8,
    /// The pings it is given back with that are still to come, none while no caller has it.
    owed: u8,
    /// Whether a call has run anything on it.
    used: bool,
    /// Whether its caller has a transaction.
    begun: bool,
    /// The trips and pings since a caller has it.
    made: usize,
    lent: watch::Sender<Lent>,
}

impl Connection {
    fn new(lent: watch::Sender<Lent>) -> Self {
        Self { opening: 2, lent, ..Self::default() }
    }

    fn trip(&mut self, trip: Trip, counted: &mut Counted) {
        if self.opening > 0 {
            if matches!(&trip, Trip::Ran(words) if words == OPENING) {
                self.opening -= 1;
            }
            return;
        }
        self.used = true;
        self.made += 1;
        self.begun |= matches!(&trip, Trip::Ran(words) if words == "BEGIN");
        counted.trips.push(trip);
        let owed = if self.begun { GIVEN_BACK_WITH } else { AFTER_A_STATEMENT };
        if std::mem::replace(&mut self.owed, owed) == 0 {
            self.lent.send_modify(|lent| {
                lent.out += 1;
                lent.most = lent.most.max(lent.out);
            });
        }
    }

    fn ping(&mut self, counted: &mut Counted) {
        counted.pings += usize::from(self.used);
        self.made += 1;
        self.lent.send_modify(|lent| lent.longest = lent.longest.max(self.made));
        self.lent.send_modify(|lent| match self.owed {
            0 => lent.unused += 1,
            1 => lent.out -= 1,
            _ => {}
        });
        self.owed = self.owed.saturating_sub(1);
        self.made *= usize::from(self.owed > 0);
        self.begun = false;
    }

    /// One message of the control plane's, counted once it is the one that has Postgres answer. A `Flush` would too, and
    /// is not counted: sqlx sends none.
    fn hear(&mut self, kind: u8, body: &[u8], counted: &mut Counted) {
        let mut texts = body.split(|byte| *byte == 0);
        let mut text = || texts.next().unwrap_or_default();
        match kind {
            b'Q' => self.trip(Trip::Ran(first_words(text())), counted),
            b'P' => {
                let (name, words) = (text().to_vec(), first_words(text()));
                self.said = Some(Trip::Prepared(words.clone()));
                self.statements.insert(name, words);
            }
            b'B' => {
                let (_portal, statement) = (text(), text());
                let words = self.statements.get(statement).cloned();
                self.said = Some(Trip::Ran(words.expect("a statement run was prepared first")));
            }
            b'S' => match self.said.take() {
                Some(trip) => self.trip(trip, counted),
                None => self.ping(counted),
            },
            // A password, and goodbye: no statement's.
            b'p' | b'X' => {}
            _ => {
                self.said.get_or_insert(Trip::Other);
            }
        }
    }
}

/// Enough of a statement to find it in the code by: how it begins, and what it reads from on.
fn first_words(sql: &[u8]) -> String {
    let sql = String::from_utf8_lossy(sql);
    let mut words: String = sql.split_whitespace().collect::<Vec<_>>().join(" ");
    if words.chars().count() <= 90 {
        return words;
    }
    let from: String =
        words.rfind(" FROM ").map(|at| words[at..].chars().take(60).collect()).unwrap_or_default();
    words = words.chars().take(60).collect();
    format!("{words}...{from}")
}

/// The relay, for as long as the test's runtime lives.
pub(super) struct Relay {
    /// The database's address through the relay.
    pub(super) url: String,
    counted: Arc<Mutex<Counted>>,
    lent: watch::Receiver<Lent>,
}

impl Relay {
    /// One in front of the database at `url`. Nothing is encrypted on the way, or it could not be read.
    pub(super) async fn to(url: &str) -> Self {
        Self::late(url, Duration::ZERO).await
    }

    /// The same, for a database that is `away`: every trip takes that long.
    pub(super) async fn slow(url: &str, away: Duration) -> Self {
        Self::answering(url, Waits { ping: away, statement: away }).await
    }

    /// The same, for a database that answers each ping `late`.
    pub(super) async fn late(url: &str, late: Duration) -> Self {
        Self::answering(url, Waits { ping: late, statement: Duration::ZERO }).await
    }

    async fn answering(url: &str, waits: Waits) -> Self {
        let place = Place::of(url);
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let here = listener.local_addr().unwrap();
        let counted = Arc::<Mutex<Counted>>::default();
        let url = format!("postgres://{}@{here}/{}?sslmode=disable", place.user, place.database);
        let (lends, lent) = watch::channel(Lent::default());
        let relay = Self { url, counted: Arc::clone(&counted), lent };
        tokio::spawn(async move {
            while let Ok((theirs, _)) = listener.accept().await {
                let postgres = TcpStream::connect(&place.server).await.unwrap();
                for end in [&theirs, &postgres] {
                    end.set_nodelay(true).unwrap();
                }
                let ((from, mut back), (mut answers, to)) = (theirs.into_split(), postgres.into_split());
                let connection = Connection::new(lends.clone());
                tokio::spawn(pass_on(from, to, Arc::clone(&counted), connection, waits));
                tokio::spawn(async move { tokio::io::copy(&mut answers, &mut back).await });
            }
        });
        relay
    }

    /// What was counted since this was last asked.
    pub(super) fn take(&self) -> Counted {
        std::mem::take(&mut *self.counted.lock().unwrap())
    }

    /// The most connections callers had at any moment since the relay's start, each until its last ping is answered for.
    pub(super) fn most_out(&self) -> usize {
        self.lent.borrow().most
    }

    /// The most trips one caller made on a connection until it was given back, since the relay's start.
    pub(super) fn longest(&self) -> usize {
        self.lent.borrow().longest
    }

    /// Waits until every connection that made a trip has been given back, with the pings that are part of it, and so has
    /// each of the `kept` that the pool opens by itself. It gives those back once too, some of them only after the
    /// stores are there and used: their pings are no call's.
    pub(super) async fn all_given_back(&self, kept: u32) {
        let at_the_start = kept as usize * usize::from(GIVEN_BACK_WITH);
        let all = |lent: &Lent| lent.out == 0 && lent.unused >= at_the_start;
        self.lent.clone().wait_for(all).await.unwrap();
    }
}

/// How long what the control plane waits for takes to reach Postgres.
#[derive(Clone, Copy)]
struct Waits {
    ping: Duration,
    statement: Duration,
}

/// Passes on what the control plane sends, each message counted before Postgres has it: whoever has the answer finds it
/// counted. Ends as either side goes.
async fn pass_on(
    from: OwnedReadHalf,
    mut to: OwnedWriteHalf,
    counted: Arc<Mutex<Counted>>,
    mut connection: Connection,
    waits: Waits,
) -> std::io::Result<()> {
    let mut from = BufReader::new(from);
    loop {
        let message = read_message(&mut from, None).await?;
        to.write_all(&message).await?;
        if message[4..8] == STARTUP.to_be_bytes() {
            break;
        }
    }
    loop {
        let kind = from.read_u8().await?;
        let message = read_message(&mut from, Some(kind)).await?;
        let ping = kind == b'S' && connection.said.is_none();
        connection.hear(kind, &message[5..], &mut counted.lock().unwrap());
        let waits = match kind {
            _ if ping => waits.ping,
            b'S' | b'Q' => waits.statement,
            _ => Duration::ZERO,
        };
        if !waits.is_zero() {
            tokio::time::sleep(waits).await;
        }
        to.write_all(&message).await?;
    }
}

/// One whole message: its kind where it has one, its length, which counts itself, and the rest.
async fn read_message(from: &mut BufReader<OwnedReadHalf>, kind: Option<u8>) -> std::io::Result<Vec<u8>> {
    let length = from.read_u32().await?;
    let mut message: Vec<u8> = kind.into_iter().chain(length.to_be_bytes()).collect();
    let head = message.len();
    message.resize(head + length as usize - 4, 0);
    from.read_exact(&mut message[head..]).await?;
    Ok(message)
}

/// Where a database is, from `postgres://user@host:port/database`.
struct Place {
    user: String,
    server: String,
    database: String,
}

impl Place {
    fn of(url: &str) -> Self {
        let parts = url.split_once("://").and_then(|(_, rest)| {
            let (user, rest) = rest.rsplit_once('@')?;
            let (server, database) = rest.split_once('/')?;
            Some((user, server, database.split('?').next()?))
        });
        let (user, server, database) =
            parts.unwrap_or_else(|| panic!("want postgres://user@host:port/database, not {url}"));
        Self { user: user.to_owned(), server: server.to_owned(), database: database.to_owned() }
    }
}

/// Just enough of a Postgres client to make a database, to hold a lock in it, and to send the relay messages whose number
/// is known. sqlx is its adapter's alone.
pub(super) struct Client(TcpStream);

impl Client {
    pub(super) async fn connect(url: &str) -> Self {
        let place = Place::of(url);
        let mut stream = TcpStream::connect(&place.server).await.unwrap();
        let named = format!("user\0{}\0database\0{}\0\0", place.user, place.database);
        stream.write_u32(8 + named.len() as u32).await.unwrap();
        stream.write_i32(STARTUP).await.unwrap();
        stream.write_all(named.as_bytes()).await.unwrap();
        let mut client = Self(stream);
        client.answered().await;
        client
    }

    /// Sends `messages` together, the last of them one that has Postgres answer, and waits until it has: the
    /// rows it gave, a NULL as an empty text.
    pub(super) async fn send(&mut self, messages: &[(u8, &str)]) -> Vec<Vec<String>> {
        let mut bytes = Vec::new();
        for (kind, body) in messages {
            bytes.push(*kind);
            bytes.extend((4 + body.len() as u32).to_be_bytes());
            bytes.extend(body.as_bytes());
        }
        self.0.write_all(&bytes).await.unwrap();
        self.answered().await
    }

    async fn answered(&mut self) -> Vec<Vec<String>> {
        let mut rows = Vec::new();
        loop {
            let (kind, length) = (self.0.read_u8().await.unwrap(), self.0.read_u32().await.unwrap());
            let mut body = vec![0; length as usize - 4];
            self.0.read_exact(&mut body).await.unwrap();
            let said = String::from_utf8_lossy(&body);
            match kind {
                b'Z' => return rows,
                b'D' => rows.push(columns(&body)),
                b'E' => panic!("Postgres refused: {said}"),
                b'R' => assert_eq!(body, [0; 4], "this test's Postgres asks for no password"),
                _ => {}
            }
        }
    }
}

/// A row's columns: how many there are, then each with its length before it, which is -1 for a NULL.
fn columns(row: &[u8]) -> Vec<String> {
    let mut rest = &row[2..];
    let mut columns = Vec::new();
    while let Some((length, after)) = rest.split_first_chunk() {
        let (column, after) = after.split_at(i32::from_be_bytes(*length).max(0) as usize);
        columns.push(String::from_utf8_lossy(column).into_owned());
        rest = after;
    }
    columns
}

/// A new database named for `what`, with nothing in it, on the throwaway Postgres `cargo xtask` starts: its address.
pub(super) async fn new_database(what: &str) -> String {
    let admin = std::env::var("WEFT_TEST_DATABASE_URL").unwrap_or_else(|_| {
        panic!("WEFT_TEST_DATABASE_URL is not set. This starts a Postgres for these tests: {WITH_POSTGRES}")
    });
    let name = format!("weft_test_trips_{what}_{}", weft_testkit::real::random_hex(8));
    let mut client = Client::connect(&admin).await;
    client.send(&[(b'Q', &format!("CREATE DATABASE {name}\0"))]).await;
    let Place { user, server, .. } = Place::of(&admin);
    format!("postgres://{user}@{server}/{name}")
}

/// Runs `statement` on the database at `url`, as whoever looks after it would.
pub(super) async fn run(url: &str, statement: &str) {
    Client::connect(url).await.send(&[(b'Q', &format!("{statement}\0"))]).await;
}

/// The rows `statement` gives on the database at `url`, asked past any relay.
pub(super) async fn rows(url: &str, statement: &str) -> Vec<Vec<String>> {
    Client::connect(url).await.send(&[(b'Q', &format!("{statement}\0"))]).await
}

#[path = "database_trips_relay_itself_tests.rs"]
mod itself;
