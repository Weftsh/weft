//! What an app is sent, read back byte for byte: an app on bare TCP that answers with the whole head it was given and
//! agrees to any switch of protocol it is asked for, a router in front of it on a port of its own, and a visitor who
//! writes their request by hand, as an attacker would.

use std::net::{Ipv4Addr, SocketAddr};
use std::sync::Arc;

use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpSocket, TcpStream};
use weft_testkit::TempDir;

use crate::RouterState;

/// The app's production, which asks nobody to sign in.
pub(crate) const SHOP: &str = "shop.weft.test";

/// The address the visitor connects from: this machine's too, and no other test's.
pub(crate) const VISITOR: Ipv4Addr = Ipv4Addr::new(127, 0, 0, 77);

/// Reads from `stream` until a blank line ends the head of an HTTP message, or until it closes.
pub(crate) async fn head(stream: &mut TcpStream) -> String {
    let (mut read, mut byte) = (Vec::new(), [0_u8; 1]);
    while !read.ends_with(b"\r\n\r\n") {
        match stream.read(&mut byte).await {
            Ok(1) => read.push(byte[0]),
            _ => break,
        }
    }
    String::from_utf8_lossy(&read).into_owned()
}

/// An app that answers every request with the head it was sent, as its body; asked to switch protocol, whatever to, it
/// agrees, and sends the head back over the switched connection.
pub(crate) async fn telling() -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap().to_string();
    tokio::spawn(async move {
        loop {
            let (mut stream, _) = listener.accept().await.unwrap();
            tokio::spawn(async move {
                let asked = head(&mut stream).await;
                let answer = match values(&asked, "upgrade").first() {
                    Some(protocol) => {
                        let agreed = "HTTP/1.1 101 Switching Protocols\r\nconnection: upgrade";
                        format!("{agreed}\r\nupgrade: {protocol}\r\n\r\n{asked}")
                    }
                    None => {
                        let length = asked.len();
                        format!(
                            "HTTP/1.1 200 OK\r\nconnection: close\r\ncontent-length: {length}\r\n\r\n{asked}"
                        )
                    }
                };
                let _gone = stream.write_all(answer.as_bytes()).await;
            });
        }
    });
    address
}

/// Every value of the header `name` in the `head` of a message.
pub(crate) fn values(head: &str, name: &str) -> Vec<String> {
    head.lines()
        .filter_map(|line| line.split_once(": "))
        .filter(|(named, _)| named.eq_ignore_ascii_case(name))
        .map(|(_, value)| value.to_owned())
        .collect()
}

/// A server's data with `prj_1`'s app at `upstream` as its production, routed by `rules`: a `vercel.json`'s redirects,
/// rewrites and headers, as its deploy reads them.
pub(crate) fn data(upstream: &str, rules: &Value) -> TempDir {
    let dir = TempDir::new("router-told");
    let routes = json!({"routes": [
        {"host": SHOP, "project": "prj_1", "revision": "rev_1", "environment": "production"}
    ]});
    std::fs::write(dir.path().join("routes.json"), routes.to_string()).unwrap();
    std::fs::create_dir_all(dir.path().join("builds/prj_1/rev_1")).unwrap();
    let mut spec = json!({
        "source": "Vercel", "build": {"output_directory": null, "env": {}},
        "services": [{"name": "web", "command": "node server.js", "kind": "Web"}],
        "redirects": [], "rewrites": [], "headers": [], "url_style": {"clean_urls": false, "trailing_slash": null},
        "crons": [], "functions": [], "images": null,
        "branches": {"ignore_command": null, "deployments_enabled": true, "per_branch": {}}, "warnings": []
    });
    for (name, rule) in rules.as_object().into_iter().flatten() {
        spec[name] = rule.clone();
    }
    std::fs::write(dir.path().join("builds/prj_1/rev_1.deploy.json"), spec.to_string()).unwrap();
    let upstreams = json!({"upstreams": {"prj_1/rev_1": upstream}});
    std::fs::write(dir.path().join("upstreams.json"), upstreams.to_string()).unwrap();
    dir
}

/// `state`'s router taking visitors' connections, as it does on a server: its address.
pub(crate) async fn listening(state: RouterState) -> SocketAddr {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    tokio::spawn(crate::serving::serve_until(listener, Arc::new(state), crate::Stop::never()));
    address
}

/// What `router` answers the visitor who writes `request` to it: the head of its answer, and what follows, which is
/// what the app was sent when the app answered.
pub(crate) async fn visit(router: SocketAddr, request: &[u8]) -> (String, String) {
    let socket = TcpSocket::new_v4().unwrap();
    socket.bind(SocketAddr::from((VISITOR, 0))).unwrap();
    let mut stream = socket.connect(router).await.unwrap();
    stream.write_all(request).await.unwrap();
    let answer = head(&mut stream).await;
    let mut told = Vec::new();
    if answer.starts_with("HTTP/1.1 101") {
        told = head(&mut stream).await.into_bytes();
    } else {
        let length = values(&answer, "content-length").first().map_or(0, |length| length.parse().unwrap());
        told.resize(length, 0);
        stream.read_exact(&mut told).await.unwrap();
    }
    (answer, String::from_utf8_lossy(&told).into_owned())
}
