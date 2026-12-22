//! How `https_get` ends a `Connection: close` answer when the peer sends no TLS close_notify.

use super::{answer_ended, response_complete};

#[test]
fn treats_unexpected_eof_as_the_end_once_bytes_have_arrived() {
    let closed = std::io::Error::new(std::io::ErrorKind::UnexpectedEof, "close_notify missing");
    assert!(answer_ended(&closed, b"HTTP/1.1 200 OK\r\n\r\n<h1>Shop</h1>"));
    assert!(!answer_ended(&closed, b""), "an empty read is a failed handshake or early drop");
    let refused = std::io::Error::new(std::io::ErrorKind::ConnectionReset, "reset");
    assert!(!answer_ended(&refused, b"HTTP/1.1 200"), "other errors stay failures");
    let rustls = std::io::Error::new(
        std::io::ErrorKind::Other,
        "peer closed connection without sending TLS close_notify: see docs",
    );
    assert!(answer_ended(&rustls, b"HTTP/1.1 200 OK\r\n\r\n"), "message match if kind differs");
}

#[test]
fn response_complete_once_content_length_is_satisfied() {
    let partial = b"HTTP/1.1 200 OK\r\nContent-Length: 13\r\n\r\n<h1>Shop";
    assert!(!response_complete(partial));
    let full = b"HTTP/1.1 200 OK\r\nContent-Length: 13\r\n\r\n<h1>Shop</h1>";
    assert!(response_complete(full));
    assert!(!response_complete(b"HTTP/1.1 200 OK\r\n\r\n"), "no Content-Length still needs EOF");
}
