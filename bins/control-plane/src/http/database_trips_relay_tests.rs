//! A relay between a control plane and its Postgres that reads Postgres's own message framing and counts each time the
//! control plane sends something and waits for the answer. It passes every byte on as it came, and at once, but for the
//! pings of `Relay::late`.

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
    /// How many connections a caller has.
    out: usize,
    /// The pings of those that no caller had.
    unused: usize,
}

/// What one connection sent since it last waited, and the statements it has prepared.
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
    lent: watch::Sender<Lent>,
}

impl Connection {
    fn new(lent: watch::Sender<Lent>) -> Self {
        Self { statements: HashMap::new(), said: None, opening: 2, owed: 0, used: false, begun: false, lent }
    }

    fn trip(&mut self, trip: Trip, counted: &mut Counted) {
        if self.opening > 0 {
            if matches!(&trip, Trip::Ran(words) if words == OPENING) {
                self.opening -= 1;
            }
            return;
        }
        self.used = true;
        self.begun |= matches!(&trip, Trip::Ran(words) if words == "BEGIN");
        counted.trips.push(trip);
        let owed = if self.begun { GIVEN_BACK_WITH } else { AFTER_A_STATEMENT };
        if std::mem::replace(&mut self.owed, owed) == 0 {
            self.lent.send_modify(|lent| lent.out += 1);
        }
    }

    fn ping(&mut self, counted: &mut Counted) {
        counted.pings += usize::from(self.used);
        self.lent.send_modify(|lent| match self.owed {
            0 => lent.unused += 1,
            1 => lent.out -= 1,
            _ => {}
        });
        self.owed = self.owed.saturating_sub(1);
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

    /// The same, for a database that answers each ping `late`.
    pub(super) async fn late(url: &str, late: Duration) -> Self {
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
                tokio::spawn(pass_on(from, to, Arc::clone(&counted), connection, late));
                tokio::spawn(async move { tokio::io::copy(&mut answers, &mut back).await });
            }
        });
        relay
    }

    /// What was counted since this was last asked.
    pub(super) fn take(&self) -> Counted {
        std::mem::take(&mut *self.counted.lock().unwrap())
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

/// Passes on what the control plane sends, each message counted before Postgres has it: whoever has the answer finds it
/// counted. Ends as either side goes.
async fn pass_on(
    from: OwnedReadHalf,
    mut to: OwnedWriteHalf,
    counted: Arc<Mutex<Counted>>,
    mut connection: Connection,
    late: Duration,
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
        if ping && !late.is_zero() {
            tokio::time::sleep(late).await;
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

/// Just enough of a Postgres client to make a database, and to send the relay messages whose number is known. sqlx is
/// its adapter's alone.
struct Client(TcpStream);

impl Client {
    async fn connect(url: &str) -> Self {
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

    /// Sends `messages` together, the last of them one that has Postgres answer, and waits until it has.
    async fn send(&mut self, messages: &[(u8, &str)]) {
        let mut bytes = Vec::new();
        for (kind, body) in messages {
            bytes.push(*kind);
            bytes.extend((4 + body.len() as u32).to_be_bytes());
            bytes.extend(body.as_bytes());
        }
        self.0.write_all(&bytes).await.unwrap();
        self.answered().await;
    }

    async fn answered(&mut self) {
        loop {
            let (kind, length) = (self.0.read_u8().await.unwrap(), self.0.read_u32().await.unwrap());
            let mut body = vec![0; length as usize - 4];
            self.0.read_exact(&mut body).await.unwrap();
            let said = String::from_utf8_lossy(&body);
            match kind {
                b'Z' => return,
                b'E' => panic!("Postgres refused: {said}"),
                b'R' => assert_eq!(body, [0; 4], "this test's Postgres asks for no password"),
                _ => {}
            }
        }
    }
}

/// A new database named for `what`, with nothing in it, on the throwaway Postgres `cargo xtask` starts: its address.
pub(super) async fn new_database(what: &str) -> String {
    let admin = std::env::var("WEFT_TEST_DATABASE_URL").expect(
        "set WEFT_TEST_DATABASE_URL to a Postgres where databases can be created without a password \
         (`cargo xtask affected` does this for you)",
    );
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

/// The second of two connections the pool keeps is given back only after a call had the first.
#[tokio::test]
async fn a_connection_the_pool_is_still_opening_is_waited_for() {
    let relay = Relay::to(&new_database("kept").await).await;
    let all_given_back = async || timeout(Duration::ZERO, relay.all_given_back(2)).await.is_ok();
    let (mut first, mut second) = (Client::connect(&relay.url).await, Client::connect(&relay.url).await);
    let opening = format!("\0{OPENING}\0\0\0");
    let ten = "\0\0\0\0\0\x01\0\0\0\x0210\0\0";
    for _ in 0..2 {
        for client in [&mut first, &mut second] {
            client.send(&[(b'P', &opening), (b'B', ten), (b'E', "\0\0\0\0\0"), (b'S', "")]).await;
        }
    }
    let ping = [(b'S', "")];
    for _ in 0..GIVEN_BACK_WITH {
        first.send(&ping).await;
    }
    first.send(&[(b'Q', "SELECT 1\0")]).await;
    first.send(&ping).await;
    for _ in 0..GIVEN_BACK_WITH {
        assert!(!all_given_back().await, "the second is not back yet");
        second.send(&ping).await;
    }
    assert!(all_given_back().await);
    second.send(&[(b'Q', "SELECT 1\0")]).await;
    assert!(!all_given_back().await, "a call has the second");
}

/// Two statements prepared, one of them run three times, a transaction of one more, and two pings between them.
#[tokio::test]
async fn a_known_number_of_statements_gives_that_number() {
    let relay = Relay::to(&new_database("relay").await).await;
    let mut client = Client::connect(&relay.url).await;
    client.send(&[(b'P', &format!("last\0{OPENING}\0\0\0")), (b'S', "")]).await;
    let ten = "\0last\0\0\0\0\x01\0\0\0\x0210\0\0";
    for statement in ["first\0SELECT 0\0\0\0", "second\0SELECT 0\0\0\0"] {
        client.send(&[(b'B', ten), (b'E', "\0\0\0\0\0"), (b'S', "")]).await;
        assert_eq!(relay.take(), Counted::default(), "what opens a connection is no call's");
        client.send(&[(b'P', statement), (b'S', "")]).await;
    }
    assert_eq!(relay.take().trips.len(), 1, "the second was prepared once it was open");

    let run = |statement: &str| format!("\0{statement}\0\0\0\0\0\0\0");
    let (one, two) = (run("one"), run("two"));
    let ask = |statement| [(b'B', statement), (b'E', "\0\0\0\0\0"), (b'C', "P\0"), (b'S', "")];
    client.send(&[(b'P', "one\0SELECT  1,\n 'one'\0\0\0"), (b'D', "Sone\0"), (b'S', "")]).await;
    for _ in 0..3 {
        client.send(&ask(&one)).await;
    }
    client.send(&[(b'S', "")]).await;
    client.send(&[(b'Q', "BEGIN\0")]).await;
    client.send(&[(b'P', "two\0SELECT 2\0\0\0"), (b'S', "")]).await;
    client.send(&ask(&two)).await;
    client.send(&[(b'Q', "COMMIT\0")]).await;
    client.send(&[(b'S', "")]).await;
    client.send(&[(b'C', "Sone\0"), (b'S', "")]).await;

    let ran = |words: &str| Trip::Ran(words.to_owned());
    let prepared = |words: &str| Trip::Prepared(words.to_owned());
    let one = "SELECT 1, 'one'";
    let mut trips = vec![prepared(one), ran(one), ran(one), ran(one), ran("BEGIN")];
    trips.extend([prepared("SELECT 2"), ran("SELECT 2"), ran("COMMIT"), Trip::Other]);
    assert_eq!(relay.take(), Counted { trips, pings: 2 });
    assert_eq!(relay.take(), Counted::default(), "each trip is counted once");
}
