//! How `https_get` ends a `Connection: close` answer when the peer sends no TLS close_notify, what it waits for, and how
//! long a scenario's router waits for it.

use std::io::{Read, Write};
use std::sync::Arc;
use std::time::Duration;

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use weft_adapter_fakes::TestCa;
use weft_ports::CertificateAuthority;
use weft_testkit::certificate_authority::ChallengeBoard;

use super::{answer_ended, ask, trusting};
use crate::steps::builds::router_beside;
use crate::steps::server_data::ServerData;
use crate::steps::under_way::UnderWay;
use crate::world::Weft;

#[test]
fn treats_unexpected_eof_as_the_end_once_bytes_have_arrived() {
    let closed = std::io::Error::new(std::io::ErrorKind::UnexpectedEof, "close_notify missing");
    assert!(answer_ended(&closed, b"HTTP/1.1 200 OK\r\n\r\n<h1>Shop</h1>"));
    assert!(!answer_ended(&closed, b""), "an empty read is a failed handshake or early drop");
    let refused = std::io::Error::new(std::io::ErrorKind::ConnectionReset, "reset");
    assert!(!answer_ended(&refused, b"HTTP/1.1 200"), "other errors stay failures");
}

/// One thread polls every scenario, and a step that keeps it busy must not hold up another's handshake, which the router
/// gives ten seconds.
#[test]
fn goes_on_asking_while_the_thread_that_polls_the_scenarios_is_busy() {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let (heard, hears) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        stream.read_exact(&mut [0; 1]).unwrap();
        heard.send(()).unwrap();
    });
    let runtime = tokio::runtime::Builder::new_multi_thread().worker_threads(1).enable_all().build().unwrap();
    runtime.block_on(async {
        let mut asked = std::pin::pin!(ask(address, String::new(), "shop.example.com".to_owned()));
        let polled = std::future::poll_fn(|cx| std::task::Poll::Ready(asked.as_mut().poll(cx).is_ready()));
        assert!(!polled.await, "it cannot have been answered yet");
        // This thread now waits for something else, as a step that starts a program does.
        hears.recv_timeout(Duration::from_secs(10)).expect("the handshake waited for this thread");
    });
}

/// Longer than a router gives a real visitor for any one step of a connection.
const HELD_UP: Duration = Duration::from_secs(31);

/// A visitor on a machine that holds it up, and the router with it, before each thing it says.
struct Visitor {
    tls: rustls::ClientConnection,
    stream: TcpStream,
}

impl Visitor {
    /// Says what its TLS has to say, `HELD_UP` later, by a clock that passes at once.
    async fn says(&mut self) {
        tokio::time::pause();
        tokio::time::sleep(HELD_UP).await;
        tokio::time::resume();
        let mut said = Vec::new();
        while self.tls.wants_write() {
            self.tls.write_tls(&mut said).unwrap();
        }
        self.stream.write_all(&said).await.unwrap();
    }

    /// Reads what the router says next, and gives how much of it is an answer's.
    async fn hears(&mut self, step: &str) -> usize {
        let mut read = [0; 4096];
        let taken = self.stream.read(&mut read).await.unwrap();
        assert!(taken > 0, "the router closed the connection of a visitor held up before {step}");
        let mut unread = &read[..taken];
        while !unread.is_empty() {
            self.tls.read_tls(&mut unread).unwrap();
        }
        self.tls.process_new_packets().unwrap().plaintext_bytes_to_read()
    }
}

/// A thousand scenarios share four threads, and the machine under them can stop for seconds: a visitor whose handshake
/// that held up had its connection closed with not a byte of an answer, as if the app had been away (CI run
/// 52290564759).
#[tokio::test]
async fn a_scenarios_router_waits_for_a_visitor_the_machine_holds_up() {
    const HOST: &str = "shop.example.com";
    let (mut data, authority) = (ServerData::new("features-https"), Arc::new(TestCa::new().unwrap()));
    let issued = authority.issue(HOST, &ChallengeBoard::for_host(HOST)).await.unwrap();
    let kept = serde_json::json!({
        "chain_pem": issued.chain_pem, "key_pem": issued.key_pem, "not_after": issued.not_after.as_millis(),
    });
    std::fs::create_dir(data.path().join("certs")).unwrap();
    std::fs::write(data.path().join(format!("certs/{HOST}.json")), kept.to_string()).unwrap();
    let config = trusting(&authority.root_pem());
    let (_, _state, https) =
        router_beside(&Weft::default(), &mut data, (None, None), None, Some(authority), &UnderWay::default())
            .await;

    let name = rustls::pki_types::ServerName::try_from(HOST).unwrap();
    let mut visitor = Visitor {
        tls: rustls::ClientConnection::new(Arc::new(config), name).unwrap(),
        stream: TcpStream::connect(https.expect("it serves HTTPS")).await.unwrap(),
    };
    visitor.says().await;
    while visitor.tls.is_handshaking() {
        visitor.hears("its first word").await;
    }
    visitor.says().await;
    let request = format!("GET / HTTP/1.1\r\nHost: {HOST}\r\nConnection: close\r\n\r\n");
    visitor.tls.writer().write_all(request.as_bytes()).unwrap();
    visitor.says().await;
    while visitor.hears("the end of its handshake, or its request").await == 0 {}
    let mut answer = [0; 9];
    visitor.tls.reader().read_exact(&mut answer).unwrap();
    assert_eq!(&answer, b"HTTP/1.1 ");
}
