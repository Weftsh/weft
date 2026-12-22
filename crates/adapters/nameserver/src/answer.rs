//! One question answered: the bytes of a query in, the bytes of the reply out. Nothing here reads a socket.
//!
//! The server is an authority, never a resolver: it answers for Weft's domains alone (the platform and
//! previews domains), refuses everything else, and never recurses, so it cannot be used to look anything up
//! or to amplify anything but its own small answers.

use std::net::IpAddr;

use hickory_proto::op::{Edns, Message, MessageType, OpCode, ResponseCode};
use hickory_proto::rr::rdata::{A, AAAA, NS, SOA, TXT};
use hickory_proto::rr::{DNSClass, RData, Record, RecordType};
use weft_domain::{Challenges, RECORD_TTL_SECONDS, Zone};

use crate::authority::{Authority, Domain, lowercase};

/// The largest answer sent over UDP, whatever a resolver offers: the size DNS Flag Day 2020 settled on,
/// which is never fragmented. A larger answer goes out truncated, and the resolver asks again over TCP.
pub(crate) const UDP_PAYLOAD: u16 = 1232;

/// How long a resolver may keep the zone's NS records, which change only with the operator's settings.
const ZONE_TTL: u32 = 3600;

/// How the question came, which bounds how large the answer may be.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Transport {
    Udp,
    Tcp,
}

/// The zone as one answer reads it: what is published, and its serial.
pub(crate) struct Snapshot<'a> {
    pub(crate) zone: &'a Zone,
    /// The values of DNS-01 challenges, as TXT records.
    pub(crate) challenges: &'a Challenges,
    pub(crate) serial: u32,
}

/// The reply to `request`, or nothing: bytes too short to carry a header, and anything that is itself a
/// reply, get no answer, so two servers can never talk to each other in a loop.
pub(crate) fn answer(
    request: &[u8],
    authority: &Authority,
    snapshot: &Snapshot<'_>,
    transport: Transport,
) -> Option<Vec<u8>> {
    let Ok(query) = Message::from_vec(request) else {
        return form_error(request);
    };
    if query.metadata.message_type != MessageType::Query {
        return None;
    }
    let reply = reply(&query, authority, snapshot);
    let limit = match transport {
        // `max_payload` is never under 512, the size every resolver takes.
        Transport::Udp => usize::from(query.max_payload().min(UDP_PAYLOAD)),
        Transport::Tcp => usize::from(u16::MAX),
    };
    let bytes = reply.to_vec().ok()?;
    if bytes.len() <= limit {
        return Some(bytes);
    }
    // Truncating leaves out the records, not the question, so what is left is measured too.
    let cut = reply.truncate().to_vec().ok()?;
    (cut.len() <= limit).then_some(cut)
}

/// FORMERR for a query whose header can be read but whose body cannot.
fn form_error(request: &[u8]) -> Option<Vec<u8>> {
    let &[high, low, flags, ..] = request else { return None };
    let is_query = flags & 0x80 == 0;
    if request.len() < 12 || !is_query {
        return None;
    }
    Message::error_msg(u16::from_be_bytes([high, low]), OpCode::Query, ResponseCode::FormErr).to_vec().ok()
}

fn reply(query: &Message, authority: &Authority, snapshot: &Snapshot<'_>) -> Message {
    let mut reply = Message::response(query.metadata.id, query.metadata.op_code);
    reply.metadata.recursion_desired = query.metadata.recursion_desired;
    // Only a query of one question, which is all any resolver sends, has it said back. Many are a query to refuse, and
    // said back they come to more than what asked them.
    if let [question] = query.queries.as_slice() {
        reply.queries.push(question.clone());
    }
    if let Some(theirs) = &query.edns {
        let mut ours = Edns::new();
        ours.set_max_payload(UDP_PAYLOAD);
        // Only EDNS version 0 exists; a resolver asking in a later one is told so (RFC 6891, 6.1.3).
        if theirs.version() > 0 {
            ours.set_rcode_high(ResponseCode::BADVERS.high());
            reply.set_edns(ours);
            reply.metadata.response_code = ResponseCode::BADVERS;
            return reply;
        }
        reply.set_edns(ours);
    }
    if query.metadata.op_code != OpCode::Query {
        reply.metadata.response_code = ResponseCode::NotImp;
        return reply;
    }
    let [question] = query.queries.as_slice() else {
        reply.metadata.response_code = ResponseCode::FormErr;
        return reply;
    };
    let name = lowercase(&question.name().to_ascii());
    let domain = match authority.domain_of(&name) {
        Some(domain) if question.query_class() == DNSClass::IN => domain,
        _ => {
            reply.metadata.response_code = ResponseCode::Refused;
            return reply;
        }
    };
    reply.metadata.authoritative = true;
    let kind = question.query_type();
    // Answers carry the name as it was asked, letter case and all: resolvers check it (DNS 0x20).
    let owner = question.name().clone();
    if name == domain.text {
        if matches!(kind, RecordType::SOA | RecordType::ANY) {
            reply.add_answer(soa(domain, authority, snapshot.serial));
        }
        if matches!(kind, RecordType::NS | RecordType::ANY) {
            for server in &authority.nameservers {
                reply.add_answer(Record::from_rdata(owner.clone(), ZONE_TTL, RData::NS(NS(server.clone()))));
            }
        }
    } else if let Some(addresses) = snapshot.zone.get(&name) {
        for address in addresses {
            let data = match (address, kind) {
                (IpAddr::V4(v4), RecordType::A | RecordType::ANY) => RData::A(A(*v4)),
                (IpAddr::V6(v6), RecordType::AAAA | RecordType::ANY) => RData::AAAA(AAAA(*v6)),
                _ => continue,
            };
            reply.add_answer(Record::from_rdata(owner.clone(), RECORD_TTL_SECONDS, data));
        }
    } else if let Some(values) = snapshot.challenges.get(&name) {
        if matches!(kind, RecordType::TXT | RecordType::ANY) {
            // A value is 43 characters (`is_challenge_value`), well inside a character-string's 255.
            let records =
                values.iter().filter_map(|value| TXT::try_new(std::iter::once(value.as_bytes())).ok());
            for txt in records {
                reply.add_answer(Record::from_rdata(owner.clone(), RECORD_TTL_SECONDS, RData::TXT(txt)));
            }
        }
    } else {
        reply.metadata.response_code = ResponseCode::NXDomain;
    }
    // No such name, or no record of the kind asked for: the SOA says for how long that holds (RFC 2308).
    if reply.answers.is_empty() {
        reply.add_authority(soa(domain, authority, snapshot.serial));
    }
    reply
}

/// The zone's SOA record. Its serial counts changes since this server started: Weft does no zone transfers,
/// so nothing compares serials across servers or restarts.
fn soa(domain: &Domain, authority: &Authority, serial: u32) -> Record {
    let data = SOA::new(
        authority.primary.clone(),
        domain.hostmaster.clone(),
        serial,
        3600,
        600,
        604_800,
        RECORD_TTL_SECONDS,
    );
    Record::from_rdata(domain.name.clone(), RECORD_TTL_SECONDS, RData::SOA(data))
}

#[cfg(test)]
#[path = "answer_tests.rs"]
mod tests;
