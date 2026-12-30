//! What a sending router has left of a call another router answered: against a peer that says only what a test has it
//! say, against real routers, and with the calling app on a real socket.

use std::convert::Infallible;
use std::sync::atomic::{AtomicUsize, Ordering};

use axum::http::Method;
use hyper::upgrade::OnUpgrade;
use hyper_util::rt::TokioIo;
use serde_json::json;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWriteExt, DuplexStream, duplex};
use tokio::net::TcpListener;
use tokio_rustls::TlsAcceptor;
use weft_adapter_crypto::ed25519_spki;
use weft_testkit::TempDir;
use weft_testkit::time_that_ran::Limit;

use super::*;
use crate::calls::Caller;
use crate::comes_to::{DONE_WITHIN, comes_to};
use crate::crossing::tests::{API, HERE, THERE, WEB, calls, key, router_at, serve_there, server};
use crate::entry::WebSocket;
use crate::hop::HopKey;
use crate::names::HOP_CALLER;
use crate::proxy::crossing;
use crate::stopping::Stop;

const PIECE: usize = 64 * 1024;
const PIECES: usize = 80;
const MOVED: &str = "HTTP/1.1 503 Service Unavailable\r\ncontent-length: 5\r\n\r\nmoved";

/// 5 MB in pieces, no two alike, and how many of them were taken.
fn in_pieces() -> (Body, Arc<AtomicUsize>, Vec<u8>) {
    let taken = Arc::new(AtomicUsize::new(0));
    let piece = |n: usize| Bytes::from(vec![u8::try_from(n).unwrap(); PIECE]);
    let whole = (0..PIECES).flat_map(piece).collect();
    let (counted, mut left) = (Arc::clone(&taken), 0..PIECES);
    let pieces = body_of(move || {
        left.next().map(|n| {
            counted.fetch_add(1, Ordering::SeqCst);
            piece(n)
        })
    });
    (pieces, taken, whole)
}

/// A body of what `next` gives, one frame at a time.
fn body_of(next: impl FnMut() -> Option<Bytes> + Send + Unpin + 'static) -> Body {
    struct Next<F>(F);
    impl<F: FnMut() -> Option<Bytes> + Unpin> HttpBody for Next<F> {
        type Data = Bytes;
        type Error = Infallible;
        fn poll_frame(
            mut self: Pin<&mut Self>,
            _: &mut Context<'_>,
        ) -> Poll<Option<Result<Frame<Bytes>, Infallible>>> {
            Poll::Ready((self.0)().map(|piece| Ok(Frame::data(piece))))
        }
    }
    Body::new(Next(next))
}

fn call(method: Method, body: Body) -> Request {
    let request = Request::builder().method(method).uri("/orders?of=7").header("host", "api.internal");
    request.header("x-order", "7").header(HOP_CALLER, "rev_web_1").body(body).unwrap()
}

/// The head of a request as it comes in on `peer`, and nothing after it.
async fn head(peer: &mut (impl AsyncRead + Unpin)) -> String {
    let mut head = Vec::new();
    while !head.ends_with(b"\r\n\r\n") {
        head.push(peer.read_u8().await.unwrap());
    }
    String::from_utf8(head).unwrap().to_ascii_lowercase()
}

async fn bytes(body: Body) -> Vec<u8> {
    body.collect().await.unwrap().to_bytes().to_vec()
}

/// Sends `request`, kept, to a peer that reads its head and then says `answer`: that head, the peer, and what came back.
async fn told(request: Request, answer: &str) -> (String, DuplexStream, Response, Option<Request>) {
    let (ours, mut peer) = duplex(1024);
    let sender = crate::forward::handshake(ours).await.unwrap();
    let says = async {
        let head = head(&mut peer).await;
        peer.write_all(answer.as_bytes()).await.unwrap();
        head
    };
    let ((answer, left), head) =
        tokio::join!(crossing(sender, "/orders?of=7", "api.internal", request, true), says);
    (head, peer, answer, left)
}

#[tokio::test]
async fn an_answer_given_without_reading_the_body_leaves_it_unread_and_ends_the_connection_after_it() {
    let (body, taken, _) = in_pieces();
    let (says, rest) = MOVED.split_at(MOVED.len() - 3);
    let (head, mut peer, answer, left) = told(call(Method::POST, body), says).await;
    assert!(head.contains("expect: 100-continue\r\n"), "{head}");
    assert_eq!((answer.status(), taken.load(Ordering::SeqCst)), (StatusCode::SERVICE_UNAVAILABLE, 0));
    let left = left.expect("nobody read the body, so the call is whole");
    assert!(!left.headers().contains_key(header::EXPECT), "it is as the app made it");
    // The connection has its turns to end in, were it to, before the rest of the answer is said.
    for _ in 0..100 {
        tokio::task::yield_now().await;
    }
    peer.write_all(rest.as_bytes()).await.unwrap();
    assert_eq!(bytes(answer.into_body()).await, b"moved", "the answer comes whole");
    // Not one byte of a body, nor the end of one, which would be read as an empty body.
    let mut after = Vec::new();
    Limit::of(DONE_WITHIN).wait_for(peer.read_to_end(&mut after)).await.expect("it ends").unwrap();
    assert_eq!(after, b"");
}

#[tokio::test]
async fn a_body_the_other_router_reads_is_taken_as_fast_as_it_reads_and_leaves_nothing_to_send_again() {
    let (body, taken, _) = in_pieces();
    let (ours, mut peer) = duplex(1024);
    let sender = crate::forward::handshake(ours).await.unwrap();
    let reads = async {
        head(&mut peer).await;
        assert_eq!(taken.load(Ordering::SeqCst), 0, "the head goes first, alone");
        peer.write_all(b"HTTP/1.1 100 Continue\r\n\r\n").await.unwrap();
        let mut read = vec![0; PIECE];
        peer.read_exact(&mut read).await.unwrap();
        // One thread runs both ends: whatever the sending end would still take, it takes in these turns.
        for _ in 0..1000 {
            tokio::task::yield_now().await;
        }
        let ahead = taken.load(Ordering::SeqCst);
        assert!((1..PIECES / 4).contains(&ahead), "{ahead} of {PIECES} pieces taken, and one read");
        while !read.ends_with(b"\r\n0\r\n\r\n") {
            read.clear();
            peer.read_buf(&mut read).await.unwrap();
        }
        peer.write_all(MOVED.as_bytes()).await.unwrap();
    };
    let sent = crossing(sender, "/orders", "api.internal", call(Method::POST, body), true);
    let ((answer, left), ()) = tokio::join!(sent, reads);
    assert_eq!((answer.status(), taken.load(Ordering::SeqCst)), (StatusCode::SERVICE_UNAVAILABLE, PIECES));
    assert!(left.is_none(), "its body is gone, whatever the answer says");
}

/// A request for a WebSocket, as `entry` and hyper mark it.
fn websocket(body: Body) -> Request {
    let mut request = call(Method::GET, body);
    request.extensions_mut().insert(WebSocket);
    let side: OnUpgrade = hyper::upgrade::on(Request::new(Body::empty()));
    request.extensions_mut().insert(side);
    request
}

#[tokio::test]
async fn a_call_with_no_body_can_be_sent_again_and_a_websocket_until_the_other_side_has_switched() {
    for request in [call(Method::GET, Body::empty()), websocket(Body::empty())] {
        let asks = request.extensions().get::<WebSocket>().is_some();
        let (first, _peer, _, left) = told(request, MOVED).await;
        assert!(!first.contains("expect:"), "{first}");
        assert_eq!(first.contains("upgrade: websocket"), asks, "{first}");
        let (second, ..) = told(left.expect("it can be sent again"), MOVED).await;
        assert_eq!(second, first, "sent again as it was");
    }
    let switches = "HTTP/1.1 101 Switching Protocols\r\nconnection: upgrade\r\nupgrade: websocket\r\n\r\n";
    let (_, _peer, answer, left) = told(websocket(Body::empty()), switches).await;
    assert_eq!((answer.status(), left.is_none()), (StatusCode::SWITCHING_PROTOCOLS, true));
}

#[tokio::test]
async fn a_body_still_waiting_when_the_other_side_switches_goes_to_it() {
    let (sent, kept) = Kept::of(websocket(Body::from("hello")));
    let mut switched = Response::new(Body::empty());
    *switched.status_mut() = StatusCode::SWITCHING_PROTOCOLS;
    assert!(kept.back(switched).1.is_none());
    assert_eq!(bytes(sent.into_body()).await, b"hello");
}

/// Answers with the request it got: its line and headers as headers, its body as its body.
async fn says_back(request: Request) -> Response {
    let mut answer = Response::builder()
        .header("x-line", format!("{} {}", request.method(), request.uri()))
        .header("x-was-order", &request.headers()["x-order"]);
    if let Some(expect) = request.headers().get(header::EXPECT) {
        answer = answer.header("x-was-expect", expect);
    }
    answer.body(Body::from(bytes(request.into_body()).await)).unwrap()
}

/// A server srv_b with a router of its own, where api runs or, `gone`, is on srv_c, called by srv_a, whose key is
/// `caller`: a connection to it over the channel.
async fn channel_to(
    caller: &(weft_adapter_crypto::RouterKey, String),
    gone: bool,
) -> (TempDir, crate::forward::Sender) {
    let dir = TempDir::new("router-kept-body");
    let (there_key, there_public) = key(&dir);
    let servers = [("srv_a", HERE, caller.1.as_str()), ("srv_b", THERE, there_public.as_str())];
    let (on, api) = if gone { ("srv_c", &[][..]) } else { ("srv_b", &[(API, "prj_api", "rev_api_1")][..]) };
    let there = server(&[], api, &calls("srv_a", on, &servers)).await;
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let app = json!({"upstreams": {"prj_api/rev_api_1": listener.local_addr().unwrap().to_string()}});
    std::fs::write(there.path().join("upstreams.json"), app.to_string()).unwrap();
    let app = axum::Router::new().fallback(says_back);
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let port = serve_there(&there, router_at(&there, 1, Some(&there_key))).await;
    let pinned = ed25519_spki(&there_public).unwrap();
    let sender = router_at(&dir, port, Some(&caller.0))
        .forwarder
        .connect_hop(THERE, pinned, &crate::waits::Waits::GIVEN)
        .await
        .unwrap();
    (there, sender)
}

#[tokio::test]
async fn a_call_one_router_did_not_take_reaches_an_app_behind_a_second_router_whole() {
    let caller_dir = TempDir::new("router-kept-body-caller");
    let caller = key(&caller_dir);
    let (large, taken, pieces) = in_pieces();
    for (body, whole) in [(Body::from("x"), b"x".to_vec()), (large, pieces)] {
        let (_gone, first) = channel_to(&caller, true).await;
        let (answer, left) =
            crossing(first, "/orders?of=7", "api.internal", call(Method::POST, body), true).await;
        assert_eq!(answer.status(), StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(taken.load(Ordering::SeqCst), 0, "not a piece was read");
        let (_there, second) = channel_to(&caller, false).await;
        let left = left.expect("the first router read none of it");
        let (answer, left) = crossing(second, "/orders?of=7", "api.internal", left, true).await;
        assert_eq!((answer.status(), left.is_none()), (StatusCode::OK, true));
        assert_eq!(
            (&answer.headers()["x-line"], &answer.headers()["x-was-order"]),
            (&"POST /orders?of=7".parse().unwrap(), &"7".parse().unwrap())
        );
        assert!(!answer.headers().contains_key("x-was-expect"), "what the router added stays off the app");
        assert!(bytes(answer.into_body()).await == whole, "the app got the same bytes");
    }
}

/// A router of the release before passes the `Expect` on with the rest, and hyper answers it all the same.
#[tokio::test]
async fn a_receiving_end_that_does_nothing_about_expect_gets_the_body() {
    let (body, _, whole) = in_pieces();
    let (ours, peer) = duplex(PIECE);
    let service = hyper::service::service_fn(|request: hyper::Request<hyper::body::Incoming>| async {
        Ok::<_, Infallible>(says_back(request.map(Body::new)).await)
    });
    tokio::spawn(hyper::server::conn::http1::Builder::new().serve_connection(TokioIo::new(peer), service));
    let sender = crate::forward::handshake(ours).await.unwrap();
    let (answer, left) = crossing(sender, "/orders", "api.internal", call(Method::POST, body), true).await;
    assert_eq!((&answer.headers()["x-was-expect"], left.is_none()), (&"100-continue".parse().unwrap(), true));
    assert!(bytes(answer.into_body()).await == whole);
}

/// web on srv_a calls api, listed on srv_b and `also_on`, over a real socket, and sends 1,000 bytes of a body of 5 MB:
/// what srv_b's end is sent first, that end, the calling app's, and how many tasks ran before the call.
async fn called_from_a_socket(
    also_on: &[&str],
) -> (String, impl AsyncRead + Unpin, TcpStream, usize, TempDir) {
    let (here_dir, there_dir) = (TempDir::new("router-kept-body"), TempDir::new("router-kept-body"));
    let ((here_key, here_public), (there_key, there_public)) = (key(&here_dir), key(&there_dir));
    let servers = [("srv_a", HERE, here_public.as_str()), ("srv_b", THERE, there_public.as_str())];
    let mut listed = calls("srv_a", "srv_b", &servers);
    listed["apps"][1]["also_on"] = json!(also_on);
    let here = server(&[(WEB, "prj_web", "rev_web_1")], &[], &listed).await;
    let there = TcpListener::bind((THERE, 0)).await.unwrap();
    let state = router_at(&here, there.local_addr().unwrap().port(), Some(&here_key));
    let takes = HopKey::of(&there_key).unwrap().server(vec![ed25519_spki(&here_public).unwrap()]).unwrap();
    let port = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = port.local_addr().unwrap();
    let caller = Caller { revision: "rev_web_1".to_owned(), from: None };
    tokio::spawn(crate::callers::accept(port, state, caller, Stop::never()));
    let before = tokio::runtime::Handle::current().metrics().num_alive_tasks();
    let mut app = TcpStream::connect(address).await.unwrap();
    app.write_all(b"POST /orders HTTP/1.1\r\nhost: api.internal\r\ncontent-length: 5000000\r\n\r\n")
        .await
        .unwrap();
    app.write_all(&[7; 1000]).await.unwrap();
    let (stream, _) = there.accept().await.unwrap();
    let mut peer = TlsAcceptor::from(Arc::new(takes)).accept(stream).await.unwrap();
    (head(&mut peer).await, peer, app, before, here)
}

#[tokio::test]
async fn an_app_that_goes_away_while_its_body_waits_leaves_no_connection_and_no_task() {
    let (head, mut peer, app, before, _here) = called_from_a_socket(&["srv_c"]).await;
    assert!(head.contains("expect: 100-continue\r\n"), "{head}");
    drop(app);
    let mut after = Vec::new();
    // Closed without TLS's own goodbye, or with it: ended either way.
    let _ended = Limit::of(DONE_WITHIN).wait_for(peer.read_to_end(&mut after)).await.expect("it ends");
    assert_eq!(after, b"", "none of the body went");
    let tasks = async || tokio::runtime::Handle::current().metrics().num_alive_tasks();
    comes_to(DONE_WITHIN, "the number of tasks", tasks, |now| *now == before).await;
}

#[tokio::test]
async fn a_call_to_an_app_on_one_server_alone_sends_its_body_without_being_asked() {
    for also_on in [&[][..], &["srv_b"]] {
        let (head, mut peer, _app, ..) = called_from_a_socket(also_on).await;
        assert!(!head.contains("expect:"), "{head}");
        let mut body = [0; 1000];
        peer.read_exact(&mut body).await.unwrap();
        assert_eq!(body, [7; 1000]);
    }
}
