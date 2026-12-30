//! The visitors of `moves.feature`'s moves over HTTPS: they ask for an app all through its move, each on a connection of
//! its own, where the edge address is at that moment or where Weft's DNS says, and what became of each is counted.

use std::collections::{HashMap, HashSet};
use std::net::SocketAddr;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use cucumber::{given, then};
use tokio::sync::RwLock;
use tokio::task::{JoinHandle, JoinSet};
use weft_adapter_fakes::FakeCloud;
use weft_adapter_nameserver::{Answered, ask};
use weft_control_plane::{AppState, InMemory};
use weft_domain::{Move, MovePhase, TeamId};
use weft_ports::{CloudStore, MoveStore};

use super::https::answer_at;
use super::moves::{ANSWER, SHOP};
use super::moves_https::comes_right;
use super::pool::{WITHIN, pool, time_passes};
use super::time_that_ran::Limit;
use crate::world::Weft;

/// How often a visitor comes.
const EVERY: Duration = Duration::from_millis(40);

/// The visitors who ask for an app over HTTPS until a step stops them, or the scenario ends.
#[derive(Debug)]
pub(crate) struct Visitors {
    arriving: Option<JoinHandle<()>>,
    stop: Arc<AtomicBool>,
    /// How many have come, answered yet or not.
    came: Arc<AtomicUsize>,
    /// What became of each, once it is known.
    asked: Arc<Mutex<Vec<Asked>>>,
    /// Held by each while it asks. A long wait passes between two visits, never in the middle of one, as no visit
    /// takes minutes.
    visiting: Arc<RwLock<()>>,
}

impl Drop for Visitors {
    fn drop(&mut self) {
        if let Some(arriving) = &self.arriving {
            arriving.abort();
        }
    }
}

/// One visit: where the move was as it began, and what went wrong.
#[derive(Debug, Clone)]
struct Asked {
    during: &'static str,
    wrong: Option<Wrong>,
}

#[derive(Debug, Clone)]
enum Wrong {
    /// The connection was refused, at the TCP or the TLS: the visitor's browser shows an error of its own.
    Refused(String),
    /// The request was sent, and answered with something else than the app's answer, or with nothing.
    Failed(String),
}

/// Where visitors arrive at any moment.
#[derive(Clone)]
enum Door {
    /// At the server the cloud routes the edge address to, each by its id.
    Edge(Arc<FakeCloud>, HashMap<String, SocketAddr>),
    /// At the address that Weft's name server, here, gives for the name, on the port every router serves HTTPS on.
    Names(SocketAddr, u16),
}

impl Door {
    async fn at(&self, state: &AppState<InMemory>, host: &str) -> Result<SocketAddr, String> {
        match self {
            Self::Edge(cloud, servers) => {
                let to = cloud.addresses().first().and_then(|address| address.routed_to.clone());
                let made = state.clouds.servers(&TeamId::first()).await.map_err(|error| error.to_string())?;
                let holder = made.iter().find(|m| m.machine.as_ref().map(|id| id.as_str()) == to.as_deref());
                let at = holder.and_then(|holder| servers.get(holder.id.as_str()));
                at.copied().ok_or_else(|| format!("the edge address leads to no server: {to:?}"))
            }
            Self::Names(name_server, port) => led_by_names(*name_server, *port, host).await,
        }
    }
}

/// Where Weft's name server at `name_server` leads a visitor of `host`.
async fn led_by_names(name_server: SocketAddr, port: u16, host: &str) -> Result<SocketAddr, String> {
    match ask(name_server, host).await {
        Ok(Answered::Addresses(at)) if !at.is_empty() => Ok(SocketAddr::new(at[0], port)),
        other => Err(format!("Weft's DNS says {other:?} of {host}")),
    }
}

/// What each visitor needs to ask.
#[derive(Clone)]
struct Visit {
    state: AppState<InMemory>,
    door: Door,
    root: String,
    /// The header that opens a protected preview, or nothing.
    opens: String,
}

impl Visit {
    async fn ask(&self, host: &str) -> Asked {
        let during = phase(&self.state).await;
        let at = match self.door.at(&self.state, host).await {
            Ok(at) => at,
            Err(why) => return Asked { during, wrong: Some(Wrong::Refused(why)) },
        };
        let wrong = match answer_at(at, &self.root, host, &self.opens).await {
            Ok(answer) if answers(&answer) => None,
            Ok(answer) => Some(Wrong::Failed(format!("https://{host}/ at {at} answered {answer:?}"))),
            Err(no) if no.refused => Some(Wrong::Refused(format!("{at}: {}", no.why))),
            Err(no) => Some(Wrong::Failed(format!("{at}: {}", no.why))),
        };
        Asked { during, wrong }
    }
}

/// Whether `answer`, a whole one, is the app's own.
pub(super) fn answers(answer: &str) -> bool {
    answer.starts_with("HTTP/1.1 200 ") && answer.contains(ANSWER)
}

pub(super) async fn moving(state: &AppState<InMemory>) -> Option<Move> {
    state.servers.moving().await.unwrap().into_iter().find(|m| m.phase.in_flight())
}

/// Where the scenario's one move is, in words.
async fn phase(state: &AppState<InMemory>) -> &'static str {
    match moving(state).await {
        None => "no move under way",
        Some(m) if m.led_at.is_some() => "the new server runs it, and visitors are led there",
        Some(m) => match m.phase {
            MovePhase::Booked => "the new server gets its build",
            MovePhase::Staged => "the old server hands it over",
            MovePhase::Switched => "the new server starts it, and visitors are not led there yet",
            _ => "the new server runs it, and visitors are not led there yet",
        },
    }
}

pub(super) fn state(world: &Weft) -> AppState<InMemory> {
    *world.control_plane.clone().expect("the control plane is not running")
}

/// Visitors begin once each name has its certificate where they arrive now.
#[given(
    regex = r"^requests for (\S+?)(?: and (\S+))? keep arriving over HTTPS at (the edge address|the address Weft's DNS gives)$"
)]
async fn requests_keep_arriving(world: &mut Weft, one: String, other: String, door: String) {
    let mut hosts = Vec::new();
    for name in [one, other].into_iter().filter(|name| !name.is_empty()) {
        let name = if name == "shop" { SHOP.to_owned() } else { name };
        hosts.push(super::hosts::scoped_host(world, &name).await);
    }
    let servers = pool(world).servers.iter().map(|s| (s.id.clone(), s.https.expect("it serves no HTTPS")));
    let servers: HashMap<_, _> = servers.collect();
    let door = match door.as_str() {
        "the edge address" => Door::Edge(world.cloud.clone().expect("no cloud"), servers),
        _ => {
            let port = servers.values().next().expect("no server is running").port();
            Door::Names(world.dns.as_ref().expect("the control plane answers no DNS").address(), port)
        }
    };
    let bypass = world.history.iter().any(|(command, _)| command.starts_with("weft bypass create"));
    let opens = bypass.then(|| format!("x-weft-protection-bypass: {}\r\n", super::bypass::created(world).0));
    let root = world.authority.as_ref().expect("the servers serve no HTTPS").root_pem();
    let visit = Visit { state: state(world), door, root, opens: opens.unwrap_or_default() };
    for host in &hosts {
        let look = async || match visit.ask(host).await.wrong {
            Some(wrong) => Err(format!("before the move: {wrong:?}")),
            None => Ok(()),
        };
        comes_right(world, EVERY, look).await;
    }
    let mut visitors = Visitors {
        arriving: None,
        stop: Arc::default(),
        came: Arc::default(),
        asked: Arc::default(),
        visiting: Arc::default(),
    };
    let (stop, came) = (Arc::clone(&visitors.stop), Arc::clone(&visitors.came));
    let (asked, visiting) = (Arc::clone(&visitors.asked), Arc::clone(&visitors.visiting));
    visitors.arriving = Some(tokio::spawn(async move {
        // Side by side: one that waits, as during the switch, keeps no other from coming.
        let mut visits = JoinSet::new();
        for host in hosts.iter().cycle() {
            if stop.load(Ordering::SeqCst) {
                break;
            }
            let here = Arc::clone(&visiting).read_owned().await;
            let (visit, host, asked) = (visit.clone(), host.clone(), Arc::clone(&asked));
            came.fetch_add(1, Ordering::SeqCst);
            visits.spawn(async move {
                let became = visit.ask(&host).await;
                asked.lock().unwrap_or_else(PoisonError::into_inner).push(became);
                drop(here);
            });
            tokio::time::sleep(EVERY).await;
        }
        while let Some(ended) = visits.join_next().await {
            ended.unwrap();
        }
    }));
    world.pool.as_mut().expect("no servers of this scenario's are running").visitors = Some(visitors);
}

fn visitors(world: &Weft) -> &Visitors {
    pool(world).visitors.as_ref().expect("no requests keep arriving over HTTPS")
}

/// Waits until `more` visitors have come.
pub(super) async fn more_come(world: &Weft, more: usize) {
    come_on(&visitors(world).came, more).await;
}

/// Waits until `came` has counted `more`, each of which has `WITHIN` from the one before it, never all of them together.
async fn come_on(came: &AtomicUsize, more: usize) {
    let (mut last, mut limit) = (came.load(Ordering::SeqCst), Limit::of(WITHIN));
    let enough = last + more;
    while last < enough {
        tokio::time::sleep(EVERY).await;
        // Judged before the look, so that however long this step was held up, one look is taken after the limit.
        let over = limit.is_over();
        let now = came.load(Ordering::SeqCst);
        if now > last {
            last = now;
            limit = Limit::of(WITHIN);
        } else {
            assert!(
                !over,
                "visitors stopped coming: {} more were to, and none did for {WITHIN:?}",
                enough - now
            );
        }
    }
}

/// `by` passes between two visits.
pub(super) async fn a_long_wait(world: &Weft, by: Duration) {
    let between = Limit::of(WITHIN).wait_for(visitors(world).visiting.write()).await;
    let _between = between.expect("a visit never ended");
    time_passes(world, by).await;
}

/// Stops the visitors, and counts what became of each, refused at the TLS apart from answered with an error.
#[then("no connection was refused, and no request failed")]
async fn none_refused(world: &mut Weft) {
    let mut visitors =
        world.pool.as_mut().and_then(|pool| pool.visitors.take()).expect("no requests arrived over HTTPS");
    visitors.stop.store(true, Ordering::SeqCst);
    let arriving = visitors.arriving.take().expect("the visitors were stopped already");
    Limit::of(2 * WITHIN).wait_for(arriving).await.expect("a visit never ended").unwrap();
    let asked = visitors.asked.lock().unwrap_or_else(PoisonError::into_inner).clone();
    if let Some(said) = said(&asked) {
        panic!("{said}");
    }
    let unled = asked.iter().filter(|asked| asked.during.ends_with("not led there yet")).count();
    assert!(unled > 0, "nobody came while the new server had no certificate: {asked:?}");
}

/// What went wrong, by the phase of the move it began in, each with the first that did; nothing when nothing did.
fn said(asked: &[Asked]) -> Option<String> {
    let mut lines = Vec::new();
    let mut phases: Vec<&str> = asked.iter().map(|asked| asked.during).collect();
    phases.dedup();
    let mut told = HashSet::new();
    phases.retain(|phase| told.insert(*phase));
    for phase in phases {
        let during: Vec<&Asked> = asked.iter().filter(|asked| asked.during == phase).collect();
        let wrong = |refused: bool| {
            let wrong = during.iter().filter_map(|asked| match asked.wrong.as_ref()? {
                Wrong::Refused(why) => refused.then_some(why),
                Wrong::Failed(why) => (!refused).then_some(why),
            });
            wrong.collect::<Vec<_>>()
        };
        for (what, wrong) in [("connections were refused", wrong(true)), ("requests failed", wrong(false))] {
            if let Some(first) = wrong.first() {
                let (n, of) = (wrong.len(), during.len());
                lines.push(format!("while {phase}, {n} of {of} {what}, the first: {first}"));
            }
        }
    }
    (!lines.is_empty()).then(|| lines.join("\n"))
}

#[cfg(test)]
mod tests {
    use tokio::net::UdpSocket;
    use tokio::time::Instant;
    use weft_adapter_nameserver::{Authority, NameServer};
    use weft_ports::Dns as _;

    use super::{Arc, Asked, AtomicUsize, Duration, Ordering, WITHIN, Wrong, come_on, led_by_names, said};

    /// The same mistake as in #1993 and #1957: twenty visitors shared one minute.
    #[tokio::test(start_paused = true)]
    async fn visitors_who_each_come_have_not_stopped_however_long_twenty_take() {
        let came = Arc::new(AtomicUsize::new(0));
        let counts = Arc::clone(&came);
        let coming = tokio::spawn(async move {
            loop {
                tokio::time::sleep(Duration::from_secs(4)).await;
                counts.fetch_add(1, Ordering::SeqCst);
            }
        });
        let since = Instant::now();
        come_on(&came, 20).await;
        assert!(since.elapsed() > WITHIN, "the machine was not slow enough: {:?}", since.elapsed());
        coming.abort();
    }

    /// Its own limit is for a `come_on` that waits for ever: the test then fails, and does not hang.
    #[tokio::test(start_paused = true)]
    async fn visitors_who_stopped_coming_fail_the_step_after_a_minute() {
        let since = Instant::now();
        let step = tokio::spawn(async { come_on(&AtomicUsize::new(0), 3).await });
        let ended = tokio::time::timeout(10 * WITHIN, step).await.expect("the step waits for ever");
        let failed = ended.unwrap_err().into_panic();
        let said = failed.downcast_ref::<String>().unwrap();
        assert_eq!(said, "visitors stopped coming: 3 more were to, and none did for 60s");
        assert_eq!(since.elapsed().as_secs(), WITHIN.as_secs());
    }

    #[tokio::test]
    async fn a_question_nobody_answered_is_asked_again_and_an_answer_counts_at_once() {
        let names = NameServer::new(Authority::new(&["weft.app"], &["ns1.weft.sh"]).unwrap());
        names.publish("shop.weft.app", &["127.0.0.7".parse().unwrap()].into()).await.unwrap();
        let socket = UdpSocket::bind("127.0.0.1:0").await.unwrap();
        let at = socket.local_addr().unwrap();
        let answering = tokio::spawn(async move {
            let mut question = [0_u8; 512];
            // The first is lost, as a datagram may be.
            socket.recv_from(&mut question).await.unwrap();
            loop {
                let (length, from) = socket.recv_from(&mut question).await.unwrap();
                socket.send_to(&names.answer_datagram(&question[..length]).unwrap(), from).await.unwrap();
            }
        });
        assert_eq!(led_by_names(at, 443, "shop.weft.app").await, Ok("127.0.0.7:443".parse().unwrap()));
        let gone = led_by_names(at, 443, "gone.weft.app").await;
        assert_eq!(gone, Err("Weft's DNS says Ok(NoSuchName) of gone.weft.app".to_owned()));
        answering.abort();
    }

    #[test]
    fn says_in_which_phase_connections_were_refused_apart_from_requests_answered_with_an_error() {
        let refused = || Some(Wrong::Refused("AccessDenied".to_owned()));
        let failed = || Some(Wrong::Failed("answered 502".to_owned()));
        let asked = [("booked", None), ("booked", refused()), ("led", failed()), ("booked", refused())];
        let asked = asked.map(|(during, wrong)| Asked { during, wrong });
        let told = "while booked, 2 of 3 connections were refused, the first: AccessDenied\n\
                    while led, 1 of 1 requests failed, the first: answered 502";
        assert_eq!(said(&asked).as_deref(), Some(told));
        assert_eq!(said(&asked[..1]), None);
    }
}
