//! WebSockets: a visitor's request to switch protocol reaches the app, and once the app agrees, the router joins
//! the two connections end to end until either closes. The router does not speak WebSocket itself, so these
//! tests use bare TCP and a made-up app that switches and then echoes what it reads.

use std::sync::Arc;

use serde_json::json;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use weft_testkit::TempDir;

use crate::{RouterState, router};

/// Reads from `stream` until a blank line ends the head of an HTTP message; the head, lower-cased.
async fn head(stream: &mut TcpStream) -> String {
    let mut read = Vec::new();
    let mut byte = [0_u8; 1];
    while !read.ends_with(b"\r\n\r\n") {
        assert_eq!(
            stream.read(&mut byte).await.unwrap(),
            1,
            "closed mid-head: {}",
            String::from_utf8_lossy(&read)
        );
        read.push(byte[0]);
    }
    String::from_utf8(read).unwrap().to_ascii_lowercase()
}

/// An app that agrees to switch to a WebSocket when asked, then echoes every byte, and answers anything else
/// with a plain 200. What it was asked is sent on `heads`.
async fn socket_app(heads: tokio::sync::mpsc::UnboundedSender<String>) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap().to_string();
    tokio::spawn(async move {
        loop {
            let (mut stream, _) = listener.accept().await.unwrap();
            let heads = heads.clone();
            tokio::spawn(async move {
                let asked = head(&mut stream).await;
                heads.send(asked.clone()).unwrap();
                if !asked.contains("upgrade: websocket") {
                    stream.write_all(b"HTTP/1.1 200 OK\r\ncontent-length: 2\r\n\r\nno").await.unwrap();
                    return;
                }
                let agreed =
                    "HTTP/1.1 101 Switching Protocols\r\nconnection: upgrade\r\nupgrade: websocket\r\n\r\n";
                stream.write_all(agreed.as_bytes()).await.unwrap();
                let mut buffer = [0_u8; 64];
                loop {
                    let n = stream.read(&mut buffer).await.unwrap_or(0);
                    if n == 0 {
                        return;
                    }
                    stream.write_all(&buffer[..n]).await.unwrap();
                }
            });
        }
    });
    address
}

/// A router on a port of its own, routing `chat.weft.test` to an app listening at `upstream`.
async fn router_for(upstream: &str) -> (String, TempDir) {
    let dir = TempDir::new("router-socket");
    let routes = json!({"routes": [
        {"host": "chat.weft.test", "project": "prj_1", "revision": "rev_1", "environment": "production"}
    ]});
    std::fs::write(dir.path().join("routes.json"), routes.to_string()).unwrap();
    std::fs::create_dir_all(dir.path().join("builds/prj_1/rev_1")).unwrap();
    let spec = json!({
        "source": "Procfile", "build": {"output_directory": null, "env": {}},
        "services": [{"name": "web", "command": "node server.js", "kind": "Web"}],
        "redirects": [], "rewrites": [], "headers": [],
        "url_style": {"clean_urls": false, "trailing_slash": null},
        "crons": [], "functions": [], "images": null,
        "branches": {"ignore_command": null, "deployments_enabled": true, "per_branch": {}},
        "warnings": []
    });
    std::fs::write(dir.path().join("builds/prj_1/rev_1.deploy.json"), spec.to_string()).unwrap();
    let upstreams = json!({"upstreams": {"prj_1/rev_1": upstream}});
    std::fs::write(dir.path().join("upstreams.json"), upstreams.to_string()).unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap().to_string();
    let app = router(Arc::new(RouterState::new(dir.path())));
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    (address, dir)
}

const ASKS_TO_SWITCH: &str = "GET /socket HTTP/1.1\r\nhost: chat.weft.test\r\nconnection: Upgrade\r\nupgrade: websocket\r\n\
    sec-websocket-key: dGhlIHNhbXBsZSBub25jZQ==\r\nsec-websocket-version: 13\r\n\r\n";

#[tokio::test]
async fn joins_a_visitors_websocket_to_the_app_and_carries_both_ways() {
    let (heads, mut asked) = tokio::sync::mpsc::unbounded_channel();
    let (router, _dir) = router_for(&socket_app(heads).await).await;
    let mut visitor = TcpStream::connect(&router).await.unwrap();
    visitor.write_all(ASKS_TO_SWITCH.as_bytes()).await.unwrap();
    let answer = head(&mut visitor).await;
    assert!(answer.starts_with("http/1.1 101"), "{answer}");
    assert!(answer.contains("upgrade: websocket"), "{answer}");
    let at_app = asked.recv().await.unwrap();
    assert!(
        at_app.contains("sec-websocket-key: dghlihnhbxbszsbub25jzq=="),
        "the app needs the handshake: {at_app}"
    );
    assert!(at_app.contains("x-forwarded-host: chat.weft.test"), "{at_app}");
    for message in ["hello", "and again"] {
        visitor.write_all(message.as_bytes()).await.unwrap();
        let mut echoed = vec![0_u8; message.len()];
        visitor.read_exact(&mut echoed).await.unwrap();
        assert_eq!(echoed, message.as_bytes());
    }
}

#[tokio::test]
async fn passes_no_switch_the_visitor_did_not_ask_for() {
    let (heads, mut asked) = tokio::sync::mpsc::unbounded_channel();
    let (router, _dir) = router_for(&socket_app(heads).await).await;
    let mut visitor = TcpStream::connect(&router).await.unwrap();
    // `Upgrade` without `Connection: upgrade` is not a request to switch (RFC 9110, section 7.8).
    let plain = "GET / HTTP/1.1\r\nhost: chat.weft.test\r\nupgrade: websocket\r\nconnection: close\r\n\r\n";
    visitor.write_all(plain.as_bytes()).await.unwrap();
    let answer = head(&mut visitor).await;
    assert!(answer.starts_with("http/1.1 200"), "{answer}");
    assert!(!asked.recv().await.unwrap().contains("upgrade:"), "a hop-by-hop upgrade reached the app");
}

/// An app that switches to what nobody asked for has said nothing the visitor can read, and what it sends next is no
/// answer: the visitor is told the app does not answer, and nobody is joined to it.
#[tokio::test]
async fn joins_nobody_to_an_app_that_switches_to_what_it_was_not_asked_for() {
    let app = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let (router, _dir) = router_for(&app.local_addr().unwrap().to_string()).await;
    tokio::spawn(async move {
        loop {
            let (mut stream, _) = app.accept().await.unwrap();
            let websocket = head(&mut stream).await.contains("upgrade: websocket");
            let other = if websocket { "h2c" } else { "websocket" };
            let agreed = format!(
                "HTTP/1.1 101 Switching Protocols\r\nconnection: upgrade\r\nupgrade: {other}\r\n\r\n"
            );
            stream.write_all(agreed.as_bytes()).await.unwrap();
        }
    });
    for asked in ["connection: upgrade\r\nupgrade: websocket\r\n", ""] {
        let mut visitor = TcpStream::connect(&router).await.unwrap();
        let request = format!("GET / HTTP/1.1\r\nhost: chat.weft.test\r\n{asked}\r\n");
        visitor.write_all(request.as_bytes()).await.unwrap();
        let answer = head(&mut visitor).await;
        assert!(answer.starts_with("http/1.1 502"), "{asked:?}: {answer}");
    }
}
