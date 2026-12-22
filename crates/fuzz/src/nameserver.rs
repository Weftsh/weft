//! Weft's own name server (decision 0050): what one datagram from anyone gets back.

use std::collections::BTreeSet;
use std::sync::OnceLock;

use weft_adapter_nameserver::{Authority, NameServer};
use weft_ports::Dns;

/// Whatever the bytes, what goes back fits in one packet that is never cut in two, says it is an answer to the query it
/// answers, and gets no answer itself. And a query that does not ask exactly one question, which is all any resolver
/// asks, gets back no more than it sent: who a datagram says it is from is its sender's word alone.
pub fn name_server(data: &[u8]) {
    let Some(reply) = server().answer_datagram(data) else { return };
    assert!(reply.len() <= 1232, "{} bytes in one datagram", reply.len());
    assert!(data.len() >= 12 && reply.len() >= 12, "an answer to no header, or one with none");
    assert_eq!(reply[..2], data[..2], "the answer names its query");
    assert_eq!(reply[2] & 0x80, 0x80, "an answer says that it is one");
    assert_eq!(server().answer_datagram(&reply), None, "an answer is never answered");
    if data[4..6] != [0, 1] {
        assert!(reply.len() <= data.len(), "{} bytes for {}", reply.len(), data.len());
    }
}

/// A server with something at a name, so an answer that carries records is reached too.
fn server() -> &'static NameServer {
    static SERVER: OnceLock<NameServer> = OnceLock::new();
    SERVER.get_or_init(|| {
        let server = NameServer::new(Authority::new(&["weft.app"], &["ns1.weft.sh"]).unwrap());
        // More than one datagram holds.
        let at: BTreeSet<_> = (0..=255).map(|n| std::net::IpAddr::from([95, 217, 0, n])).collect();
        weft_testkit::block_on(server.publish("a.weft.app", &at)).unwrap();
        server
    })
}
