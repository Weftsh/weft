//! `DomainResolver` as a stub resolver (decision 0098): a custom domain asked of a recursive resolver, as a visitor's
//! machine asks it, keeping the names it is an alias of as well as its addresses. The resolver is the system's (the
//! first `nameserver` in `/etc/resolv.conf`) or one the operator names; the question goes over UDP, and again over
//! TCP when the answer comes back truncated. A name's TXT records are asked the same way (decision 0182).

use std::io;
use std::net::{IpAddr, SocketAddr};
use std::time::Duration;

use hickory_proto::op::{Message, Query, ResponseCode};
use hickory_proto::rr::{Name, RData, RecordType};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpStream, UdpSocket};
use weft_domain::Resolved;
use weft_ports::DomainResolver;

/// How long each question waits for its answer. A domain's two questions (IPv4 and IPv6) are asked at once, so a
/// check waits this long at most, and again only for an answer too long for UDP.
const WAIT: Duration = Duration::from_secs(2);

/// How many aliases are followed before a chain is taken as a loop.
const MOST_ALIASES: usize = 8;

/// Asks one recursive resolver.
#[derive(Debug, Clone, Copy)]
pub struct StubResolver {
    server: SocketAddr,
}

impl StubResolver {
    /// Asks the resolver at `server`.
    pub fn at(server: SocketAddr) -> Self {
        Self { server }
    }

    /// Asks the system's resolver: the first `nameserver` in `/etc/resolv.conf`.
    pub fn system() -> io::Result<Self> {
        Self::from_resolv_conf(&std::fs::read_to_string("/etc/resolv.conf")?)
    }

    /// Asks the first `nameserver` that `resolv_conf` names, on port 53.
    pub fn from_resolv_conf(resolv_conf: &str) -> io::Result<Self> {
        resolv_conf
            .lines()
            .filter_map(|line| line.trim().strip_prefix("nameserver"))
            .filter_map(|rest| rest.trim().split('%').next()?.parse::<IpAddr>().ok())
            .map(|address| Self::at(SocketAddr::new(address, 53)))
            .next()
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "/etc/resolv.conf names no nameserver"))
    }

    /// Where it asks.
    pub fn server(&self) -> SocketAddr {
        self.server
    }

    async fn ask(&self, name: &Name, kind: RecordType) -> Result<Message, String> {
        let mut query = Message::query();
        query.metadata.recursion_desired = true;
        query.add_query(Query::query(name.clone(), kind));
        let bytes = query.to_vec().map_err(|e| e.to_string())?;
        let reply = match tokio::time::timeout(WAIT, self.over_udp(&bytes)).await {
            Ok(Ok(reply)) => reply,
            Ok(Err(error)) => {
                return Err(format!("the resolver at {} could not be asked: {error}", self.server));
            }
            Err(_) => {
                return Err(format!(
                    "the resolver at {} did not answer within {} seconds",
                    self.server,
                    secs()
                ));
            }
        };
        let reply = self.checked(&query, &reply)?;
        if !reply.metadata.truncation {
            return Ok(reply);
        }
        match tokio::time::timeout(WAIT, self.over_tcp(&bytes)).await {
            Ok(Ok(reply)) => self.checked(&query, &reply),
            Ok(Err(error)) => {
                Err(format!("the resolver at {} could not be asked over TCP: {error}", self.server))
            }
            Err(_) => Err(format!("the resolver at {} did not answer over TCP in time", self.server)),
        }
    }

    fn checked(&self, query: &Message, reply: &[u8]) -> Result<Message, String> {
        let reply =
            Message::from_vec(reply).map_err(|e| format!("the resolver's answer could not be read: {e}"))?;
        if reply.metadata.id != query.metadata.id {
            return Err(format!("the resolver at {} answered another question", self.server));
        }
        Ok(reply)
    }

    async fn over_udp(&self, bytes: &[u8]) -> io::Result<Vec<u8>> {
        let local: SocketAddr =
            if self.server.is_ipv4() { ([0, 0, 0, 0], 0).into() } else { ([0_u16; 8], 0).into() };
        let socket = UdpSocket::bind(local).await?;
        socket.connect(self.server).await?;
        socket.send(bytes).await?;
        let mut buffer = vec![0_u8; 4096];
        let length = socket.recv(&mut buffer).await?;
        buffer.truncate(length);
        Ok(buffer)
    }

    async fn over_tcp(&self, bytes: &[u8]) -> io::Result<Vec<u8>> {
        let length = u16::try_from(bytes.len()).map_err(io::Error::other)?;
        let mut stream = TcpStream::connect(self.server).await?;
        stream.write_all(&length.to_be_bytes()).await?;
        stream.write_all(bytes).await?;
        let mut length = [0_u8; 2];
        stream.read_exact(&mut length).await?;
        let mut buffer = vec![0_u8; usize::from(u16::from_be_bytes(length))];
        stream.read_exact(&mut buffer).await?;
        Ok(buffer)
    }
}

fn secs() -> u64 {
    WAIT.as_secs()
}

fn same(a: &Name, b: &Name) -> bool {
    a.to_ascii().trim_end_matches('.').eq_ignore_ascii_case(b.to_ascii().trim_end_matches('.'))
}

/// The aliases of `asked` in `reply`, in the order its CNAMEs lead, and the last of them (`asked` with none).
fn followed(asked: &Name, reply: &Message) -> (Vec<String>, Name) {
    let mut aliases = Vec::new();
    let mut current = asked.clone();
    while aliases.len() < MOST_ALIASES {
        let next = reply.answers.iter().find_map(|record| match &record.data {
            RData::CNAME(target) if same(&record.name, &current) => Some(target.0.clone()),
            _ => None,
        });
        let Some(next) = next else { break };
        aliases.push(next.to_ascii().trim_end_matches('.').to_owned());
        current = next;
    }
    (aliases, current)
}

/// The aliases of `asked` in `reply`, in the order its CNAMEs lead, and the addresses of the last.
fn read(asked: &Name, reply: &Message) -> (Vec<String>, Vec<IpAddr>) {
    let (aliases, current) = followed(asked, reply);
    let addresses = reply
        .answers
        .iter()
        .filter(|record| same(&record.name, &current))
        .filter_map(|record| match &record.data {
            RData::A(a) => Some(IpAddr::V4(a.0)),
            RData::AAAA(aaaa) => Some(IpAddr::V6(aaaa.0)),
            _ => None,
        })
        .collect();
    (aliases, addresses)
}

/// The TXT values of `asked` in `reply`, at the end of its aliases: each record's strings joined as one.
fn read_txt(asked: &Name, reply: &Message) -> Vec<String> {
    let (_, current) = followed(asked, reply);
    reply
        .answers
        .iter()
        .filter(|record| same(&record.name, &current))
        .filter_map(|record| match &record.data {
            RData::TXT(txt) => {
                let joined: Vec<u8> = txt.txt_data.iter().flat_map(|part| part.iter().copied()).collect();
                Some(String::from_utf8_lossy(&joined).into_owned())
            }
            _ => None,
        })
        .collect()
}

/// What one answer says: its aliases and addresses (none for a name DNS has no record for), or why it is no answer.
fn answered(asked: &Name, reply: &Result<Message, String>) -> Result<(Vec<String>, Vec<IpAddr>), String> {
    Ok(read(asked, records(reply)?))
}

/// An answer that says what DNS holds, which may be nothing, or why it is no answer.
fn records(reply: &Result<Message, String>) -> Result<&Message, String> {
    let reply = reply.as_ref().map_err(Clone::clone)?;
    match reply.metadata.response_code {
        // A name that does not exist may still be an alias of one that does not: the chain is kept.
        ResponseCode::NoError | ResponseCode::NXDomain => Ok(reply),
        other => Err(format!("the resolver answered {other}")),
    }
}

fn name(asked: &str) -> Result<Name, String> {
    Name::from_ascii(asked).map_err(|e| format!("{asked} is not a name DNS can ask for: {e}"))
}

impl DomainResolver for StubResolver {
    async fn resolve(&self, domain: &str) -> Result<Resolved, String> {
        let name = name(domain)?;
        let (v4, v6) = tokio::join!(self.ask(&name, RecordType::A), self.ask(&name, RecordType::AAAA));
        let (aliases, mut addresses) = answered(&name, &v4)?;
        let (more_aliases, v6) = answered(&name, &v6)?;
        addresses.extend(v6);
        Ok(Resolved { aliases: if aliases.is_empty() { more_aliases } else { aliases }, addresses })
    }

    async fn txt(&self, asked: &str) -> Result<Vec<String>, String> {
        let name = name(asked)?;
        let reply = self.ask(&name, RecordType::TXT).await;
        Ok(read_txt(&name, records(&reply)?))
    }
}

#[cfg(test)]
#[path = "resolver_tests.rs"]
mod tests;
