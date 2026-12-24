//! Asking a name server, as a resolver would: what Weft's own tests and its operators' checks use to see a
//! name resolve.

use std::io;
use std::net::{IpAddr, SocketAddr};
use std::time::Duration;

use hickory_proto::op::{Message, Query, ResponseCode};
use hickory_proto::rr::{Name, RData, RecordType};
use tokio::net::UdpSocket;
use tokio::time::Instant;

/// How long a question waits for its answer before it is asked again.
const WAIT: Duration = Duration::from_secs(2);

/// How long a name is asked for in all, however often: far past what a server on a busy machine takes to answer.
const ANSWERED_WITHIN: Duration = Duration::from_secs(60);

/// What a name server said of a name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Answered {
    /// It exists, at these addresses: IPv4 first, then IPv6. None when it holds no address.
    Addresses(Vec<IpAddr>),
    /// No such name (NXDOMAIN).
    NoSuchName,
    /// The server does not answer for it (REFUSED).
    Refused,
    /// Any other answer, by its code.
    Other(String),
}

/// Asks the name server at `server` for `name`'s IPv4, then IPv6, addresses over UDP, again while nothing answers, for
/// a minute at most.
pub async fn ask(server: SocketAddr, name: &str) -> io::Result<Answered> {
    let deadline = Instant::now() + ANSWERED_WITHIN;
    let mut addresses = Vec::new();
    for kind in [RecordType::A, RecordType::AAAA] {
        let reply = until_answered(server, name, kind, deadline).await?;
        match reply.metadata.response_code {
            ResponseCode::NoError => {}
            ResponseCode::NXDomain => return Ok(Answered::NoSuchName),
            ResponseCode::Refused => return Ok(Answered::Refused),
            other => return Ok(Answered::Other(other.to_string())),
        }
        addresses.extend(reply.answers.iter().filter_map(|record| match &record.data {
            RData::A(a) => Some(IpAddr::V4(a.0)),
            RData::AAAA(aaaa) => Some(IpAddr::V6(aaaa.0)),
            _ => None,
        }));
    }
    Ok(Answered::Addresses(addresses))
}

/// Asks the name server at `server` for the TXT values at `name` over UDP, as an ACME authority checks a DNS-01
/// value (decision 0101), again while nothing answers, for a minute at most. None where it holds none, or answers no
/// such name.
pub async fn ask_txt(server: SocketAddr, name: &str) -> io::Result<Vec<String>> {
    let reply = until_answered(server, name, RecordType::TXT, Instant::now() + ANSWERED_WITHIN).await?;
    Ok(reply
        .answers
        .iter()
        .filter_map(|record| match &record.data {
            RData::TXT(txt) => Some(txt.to_string()),
            _ => None,
        })
        .collect())
}

/// The answer to a question asked again until `deadline` while nobody answers it, as a resolver does: a datagram that
/// was lost, or a name server that a busy machine did not run in time, says nothing about the name. Whatever is
/// answered counts at once.
async fn until_answered(
    server: SocketAddr,
    name: &str,
    kind: RecordType,
    deadline: Instant,
) -> io::Result<Message> {
    loop {
        let until = deadline.min(Instant::now() + WAIT);
        match exchange(server, name, kind, until).await {
            Err(error) if error.kind() == io::ErrorKind::TimedOut && Instant::now() < deadline => {}
            answered => return answered,
        }
    }
}

/// One question, sent once, and its answer by `until`, checked to be the answer to it. Private, so that nobody takes
/// one lost datagram for an answer.
async fn exchange(server: SocketAddr, name: &str, kind: RecordType, until: Instant) -> io::Result<Message> {
    let name = Name::from_ascii(name).map_err(|e| io::Error::new(io::ErrorKind::InvalidInput, e))?;
    let mut query = Message::query();
    query.add_query(Query::query(name, kind));
    let bytes = query.to_vec().map_err(io::Error::other)?;
    let local: SocketAddr = if server.is_ipv4() { ([0, 0, 0, 0], 0).into() } else { ([0_u16; 8], 0).into() };
    let socket = UdpSocket::bind(local).await?;
    socket.connect(server).await?;
    socket.send(&bytes).await?;
    let mut buffer = vec![0_u8; 4096];
    let length = tokio::time::timeout_at(until, socket.recv(&mut buffer))
        .await
        .map_err(|_| io::Error::new(io::ErrorKind::TimedOut, format!("{server} did not answer")))??;
    let reply = Message::from_vec(buffer.get(..length).unwrap_or_default())
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
    if reply.metadata.id != query.metadata.id {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "an answer to another question"));
    }
    Ok(reply)
}

#[cfg(test)]
#[path = "client_tests.rs"]
mod tests;
