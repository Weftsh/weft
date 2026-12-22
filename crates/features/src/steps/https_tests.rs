//! How `https_get` ends a `Connection: close` answer when the peer sends no TLS close_notify, and what it waits for.

use std::io::Read;
use std::time::Duration;

use super::{answer_ended, ask};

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
