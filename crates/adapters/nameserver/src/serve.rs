//! The sockets: questions over UDP and over TCP on the same port, each answered by `answer`.

use std::collections::BTreeMap;
use std::future::Future;
use std::io;
use std::net::{IpAddr, Ipv6Addr, SocketAddr};
use std::pin::Pin;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream, UdpSocket};
use tokio::sync::Semaphore;
use tokio::task::JoinSet;
use tokio::time::timeout;

use crate::NameServer;
use crate::answer::Transport;
use crate::seldom::Seldom;

/// How long a TCP connection may take to send a whole question, or to take its answer, before it is closed.
const IDLE: Duration = Duration::from_secs(10);

/// What TCP connections are held to. The first alone let one host hold every one of them, asking a question on each now
/// and then, for as long as it liked.
#[derive(Debug, Clone, Copy)]
struct Limits {
    /// The most answered at once. One more is closed as it comes: a resolver falls back to another server.
    connections: usize,
    /// The most of those one host holds (`host`).
    each_host: usize,
    /// The longest one is held, however much is asked on it: a resolver with more to ask connects again.
    life: Duration,
}

const LIMITS: Limits = Limits { connections: 256, each_host: 8, life: Duration::from_secs(60) };

/// The largest question taken over UDP. A larger datagram is cut there, and so cannot be read: FORMERR.
const DATAGRAM: usize = 4096;

/// Questions answered for as long as it is polled. It never ends.
pub type Answers = Pin<Box<dyn Future<Output = ()> + Send>>;

/// A name server bound to its port, which answers over UDP and over TCP each for as long as its loop runs. Whoever
/// serves runs them where the end of one, by a panic say, is seen: on tasks of their own here, a name server that had
/// stopped answering would have gone on as if it were well.
pub struct Serving {
    /// Where it answers, over UDP and TCP both.
    pub address: SocketAddr,
    pub udp: Answers,
    pub tcp: Answers,
}

impl std::fmt::Debug for Serving {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Serving").field("address", &self.address).finish_non_exhaustive()
    }
}

impl NameServer {
    /// Takes `listen` for UDP and TCP both, to answer on once what this gives back is run. Port 0 takes a port free
    /// for both.
    pub async fn serve(&self, listen: SocketAddr) -> io::Result<Serving> {
        self.serve_within(listen, LIMITS).await
    }

    async fn serve_within(&self, listen: SocketAddr, limits: Limits) -> io::Result<Serving> {
        let (udp, tcp) = bind(listen).await?;
        let address = udp.local_addr()?;
        let (udp, tcp) = (datagrams(self.clone(), udp), connections(self.clone(), tcp, limits));
        Ok(Serving { address, udp: Box::pin(udp), tcp: Box::pin(tcp) })
    }
}

/// A UDP socket and a TCP listener on one port. For port 0 the kernel picks UDP's, and another program may
/// hold that port for TCP: then another is tried.
async fn bind(listen: SocketAddr) -> io::Result<(UdpSocket, TcpListener)> {
    let mut last = io::Error::other("no port was free for both UDP and TCP");
    for _ in 0..8 {
        let udp = UdpSocket::bind(listen).await?;
        match TcpListener::bind(udp.local_addr()?).await {
            Ok(tcp) => return Ok((udp, tcp)),
            Err(error) if listen.port() == 0 => last = error,
            Err(error) => return Err(error),
        }
    }
    Err(last)
}

async fn datagrams(server: NameServer, socket: UdpSocket) {
    let mut buffer = vec![0_u8; DATAGRAM];
    let mut unsent = Seldom::of("answers that could not be sent");
    loop {
        // An error here is one datagram's (a resolver gone before its answer): the next is read as ever. What goes back
        // is held by the fuzz target `name_server`.
        // ast-grep-ignore: datagram-from-anyone-unfuzzed
        let Ok((length, from)) = socket.recv_from(&mut buffer).await else { continue };
        let Some(reply) = buffer.get(..length).and_then(|request| server.answer_datagram(request)) else {
            continue;
        };
        // An answer that cannot be sent is lost as UDP loses any: the resolver asks again. Anyone can ask for one, by a
        // datagram that says it is from an address or a port nothing can be sent to.
        if let Err(error) = socket.send_to(&reply, from).await {
            unsent.happened(&error, Instant::now());
        }
    }
}

async fn connections(server: NameServer, listener: TcpListener, limits: Limits) {
    let permits = Arc::new(Semaphore::new(limits.connections));
    let held = Held::default();
    let mut untaken = Seldom::of("connections that could not be taken");
    // Held here, so that they end with the loop; each lasts `limits.life` at most.
    let mut conversations = JoinSet::new();
    loop {
        while conversations.try_join_next().is_some() {}
        let (stream, from) = match listener.accept().await {
            Ok(accepted) => accepted,
            Err(error) => {
                // Out of file descriptors, most likely: let some connections close before taking more.
                untaken.happened(&error, Instant::now());
                tokio::time::sleep(Duration::from_millis(100)).await;
                continue;
            }
        };
        let Some(share) = held.one_more(host(from.ip()), limits.each_host) else { continue };
        let Ok(permit) = Arc::clone(&permits).try_acquire_owned() else { continue };
        let server = server.clone();
        conversations.spawn(async move {
            // Too long is the resolver's own affair, as an idle connection's is: it connects again.
            let _ = timeout(limits.life, converse(&server, stream)).await;
            drop((share, permit));
        });
    }
}

/// Who a connection counts against: its IPv4 address, or the /64 its IPv6 address is in, which is the least a host is
/// given and so a host's whole choice of addresses.
fn host(from: IpAddr) -> IpAddr {
    match from.to_canonical() {
        IpAddr::V6(v6) => IpAddr::V6(Ipv6Addr::from_bits(v6.to_bits() >> 64 << 64)),
        v4 @ IpAddr::V4(_) => v4,
    }
}

/// How many connections each host holds: only those holding one are in it.
#[derive(Debug, Clone, Default)]
struct Held(Arc<Mutex<BTreeMap<IpAddr, usize>>>);

impl Held {
    /// Counts one more for `host`, until what this answers is dropped; nothing when it holds `most` already.
    fn one_more(&self, host: IpAddr, most: usize) -> Option<Share> {
        let mut held = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let count = held.get(&host).copied().unwrap_or(0);
        (count < most).then(|| {
            held.insert(host, count + 1);
            Share { of: self.clone(), host }
        })
    }
}

/// One connection of a host's, given back when dropped, however its conversation ended.
#[derive(Debug)]
struct Share {
    of: Held,
    host: IpAddr,
}

impl Drop for Share {
    fn drop(&mut self) {
        let mut held = self.of.0.lock().unwrap_or_else(PoisonError::into_inner);
        match held.get_mut(&self.host) {
            Some(count) if *count > 1 => *count -= 1,
            _ => drop(held.remove(&self.host)),
        }
    }
}

/// Questions and answers on one connection, each framed by its length (RFC 1035, 4.2.2), until the resolver
/// closes it, goes quiet, or sends something that gets no answer.
async fn converse(server: &NameServer, mut stream: TcpStream) {
    loop {
        let mut length = [0_u8; 2];
        if !matches!(timeout(IDLE, stream.read_exact(&mut length)).await, Ok(Ok(_))) {
            return;
        }
        let mut request = vec![0_u8; usize::from(u16::from_be_bytes(length))];
        if !matches!(timeout(IDLE, stream.read_exact(&mut request)).await, Ok(Ok(_))) {
            return;
        }
        let Some(reply) = server.answer(&request, Transport::Tcp) else { return };
        let Ok(size) = u16::try_from(reply.len()) else { return };
        let framed = [size.to_be_bytes().as_slice(), &reply].concat();
        if !matches!(timeout(IDLE, stream.write_all(&framed)).await, Ok(Ok(()))) {
            return;
        }
    }
}

#[cfg(test)]
#[path = "serve_tests.rs"]
mod tests;
