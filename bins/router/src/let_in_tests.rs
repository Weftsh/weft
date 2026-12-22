//! Access taken away from someone with a connection open, tried on real connections: what they hold closes, and
//! nobody else's does.

use std::time::Duration;

use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use weft_adapter_crypto::{Ed25519Signer, RandomTokens};
use weft_adapter_fakes::ManualClock;
use weft_contracts::{NamedGroups, PREVIEW_COOKIE, PreviewGrant, ShareLink};
use weft_ports::{Signer, Tokens};
use weft_testkit::TempDir;

use super::*;
use crate::stopping::Stop;

const NOW: u64 = 1_000_000;
const HOUR: u64 = 3_600_000;
const PREVIEW: &str = "x--shop.preview.test";
const PRODUCTION: &str = "shop.weft.test";

/// An app that echoes on a WebSocket, and answers anything else with a stream of events, one now and the next never.
async fn app() -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap().to_string();
    tokio::spawn(async move {
        loop {
            let (mut stream, _) = listener.accept().await.unwrap();
            tokio::spawn(async move {
                if head(&mut stream).await.contains("upgrade: websocket") {
                    let agreed = "HTTP/1.1 101 Switching Protocols\r\nconnection: upgrade\r\nupgrade: websocket\r\n\r\n";
                    stream.write_all(agreed.as_bytes()).await.unwrap();
                } else {
                    let events = "HTTP/1.1 200 OK\r\ncontent-type: text/event-stream\r\ntransfer-encoding: chunked\r\n\r\n\
                        9\r\ndata: 1\n\n\r\n";
                    stream.write_all(events.as_bytes()).await.unwrap();
                }
                let (mut read, mut write) = stream.split();
                let _closed = tokio::io::copy(&mut read, &mut write).await;
            });
        }
    });
    address
}

/// Reads the head of an HTTP message, lower-cased.
async fn head(stream: &mut TcpStream) -> String {
    let (mut read, mut byte) = (Vec::new(), [0_u8; 1]);
    while !read.ends_with(b"\r\n\r\n") && stream.read(&mut byte).await.unwrap() == 1 {
        read.push(byte[0]);
    }
    String::from_utf8(read).unwrap().to_ascii_lowercase()
}

/// A project's preview and production, both of one app, and a router serving them.
struct Shop {
    dir: TempDir,
    state: Arc<RouterState>,
    clock: Arc<ManualClock>,
    signer: Ed25519Signer,
    address: String,
}

impl Shop {
    async fn new() -> Self {
        let (dir, signer) = (TempDir::new("router-let-in"), Ed25519Signer::ephemeral());
        let clock = Arc::new(ManualClock::at(NOW));
        let state = Arc::new(RouterState::new(dir.path()).with_clock(Arc::clone(&clock)));
        let spec = json!({
            "source": "Procfile", "build": {"output_directory": null, "env": {}},
            "services": [{"name": "web", "command": "node server.js", "kind": "Web"}],
            "redirects": [], "rewrites": [], "headers": [],
            "url_style": {"clean_urls": false, "trailing_slash": null},
            "crons": [], "functions": [], "images": null,
            "branches": {"ignore_command": null, "deployments_enabled": true, "per_branch": {}},
            "warnings": []
        });
        std::fs::create_dir_all(dir.path().join("builds/prj_shop/rev_1")).unwrap();
        std::fs::write(dir.path().join("builds/prj_shop/rev_1.deploy.json"), spec.to_string()).unwrap();
        let upstreams = json!({"upstreams": {"prj_shop/rev_1": app().await}});
        std::fs::write(dir.path().join("upstreams.json"), upstreams.to_string()).unwrap();
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap().to_string();
        tokio::spawn(crate::serving::serve_until(listener, Arc::clone(&state), Stop::never()));
        let shop = Self { dir, state, clock, signer, address };
        shop.hears(|_| {});
        shop
    }

    /// The router reads the table everyone here is let in by, changed by `change`, and goes round.
    fn hears(&self, change: impl FnOnce(&mut Value)) {
        let mut table = json!({
            "routes": [
                {"host": PREVIEW, "project": "prj_shop", "revision": "rev_1", "environment": "preview"},
                {"host": PRODUCTION, "project": "prj_shop", "revision": "rev_1", "environment": "production"}
            ],
            "access": [{
                "project": "prj_shop", "allowed": ["team-members", "share-links"], "protect_production": false,
                "revoked_links": []
            }],
            "bypass": [{"project": "prj_shop", "digest": RandomTokens.digest("wbt_ci"), "scope": "previews"}],
            "sign_in": {"url": "http://cp.test", "key": self.signer.public_key(), "members": ["octocat"]},
            "key": self.signer.public_key()
        });
        change(&mut table);
        crate::whole::write(&self.dir.path().join("routes.json"), table.to_string().as_bytes()).unwrap();
        self.state.report_load(0).unwrap();
    }

    fn link(&self) -> String {
        let link = ShareLink {
            kind: ShareLink::KIND.to_owned(),
            project: "prj_shop".to_owned(),
            issued_at: NOW,
            expires_at: NOW + 24 * HOUR,
            id: Some("shr_1".to_owned()),
        };
        format!("cookie: {SHARE_COOKIE}={}\r\n", link.encode(|json| self.signer.sign(json)))
    }

    fn member(&self) -> String {
        let grant = PreviewGrant {
            host: PREVIEW.to_owned(),
            project: "prj_shop".to_owned(),
            login: "octocat".to_owned(),
            github_id: None,
            groups: NamedGroups::default(),
            issued_at: NOW,
            expires_at: NOW + HOUR,
            challenge: RandomTokens.digest("wbt_verifier"),
        };
        format!("cookie: {PREVIEW_COOKIE}={}~wbt_verifier\r\n", grant.encode(|json| self.signer.sign(json)))
    }

    /// Asks `host` with `credential` (a header) for a WebSocket (`socket`) or the stream of events; the connection,
    /// once the app has answered on it.
    async fn open(&self, host: &str, credential: &str, socket: bool) -> TcpStream {
        let switch = if socket { "connection: upgrade\r\nupgrade: websocket\r\n" } else { "" };
        let mut stream = TcpStream::connect(&self.address).await.unwrap();
        let asked = format!("GET /live HTTP/1.1\r\nhost: {host}\r\n{credential}{switch}\r\n");
        stream.write_all(asked.as_bytes()).await.unwrap();
        let answer = head(&mut stream).await;
        assert!(answer.starts_with(if socket { "http/1.1 101" } else { "http/1.1 200" }), "{answer}");
        stream
    }
}

/// Whether the router closes `stream`, whatever it still sends on it first.
async fn closes(mut stream: TcpStream) -> bool {
    let mut rest = Vec::new();
    tokio::time::timeout(Duration::from_secs(2), stream.read_to_end(&mut rest)).await.is_ok()
}

/// Whether the app still answers on the WebSocket `stream`.
async fn echoes(stream: &mut TcpStream) -> bool {
    let mut echoed = [0_u8; 2];
    stream.write_all(b"hi").await.is_ok() && stream.read_exact(&mut echoed).await.is_ok() && &echoed == b"hi"
}

#[tokio::test]
async fn a_websocket_closes_once_the_link_token_or_membership_that_opened_it_is_taken_away() {
    let shop = Shop::new().await;
    let revoked: [(&str, String, &str, Value); 3] = [
        ("a share link", shop.link(), "/access/0/revoked_links", json!(["shr_1"])),
        ("a bypass token", format!("{BYPASS_HEADER}: wbt_ci\r\n"), "/bypass", json!([])),
        ("a member", shop.member(), "/sign_in/members", json!([])),
    ];
    for (who, credential, at, without) in revoked {
        shop.hears(|_| {});
        let mut theirs = shop.open(PREVIEW, &credential, true).await;
        shop.hears(|table| {
            table["access"][0]["allowed"] = json!(["team-members", "share-links", "user:hubot"]);
        });
        assert!(echoes(&mut theirs).await, "{who} still let in, whatever else the table changes");
        shop.hears(|table| *table.pointer_mut(at).unwrap() = without);
        assert!(closes(theirs).await, "{who} no longer let in");
    }
}

#[tokio::test]
async fn a_stream_of_events_ends_as_a_websocket_does() {
    let shop = Shop::new().await;
    let theirs = shop.open(PREVIEW, &shop.link(), false).await;
    shop.hears(|table| table["access"][0]["revoked_links"] = json!(["shr_1"]));
    assert!(closes(theirs).await);
}

#[tokio::test]
async fn public_productions_connections_outlast_every_deploy_until_it_is_protected_or_gone() {
    let shop = Shop::new().await;
    let mut visitor = shop.open(PRODUCTION, "", true).await;
    shop.hears(|table| table["routes"][1]["revision"] = json!("rev_2"));
    assert!(echoes(&mut visitor).await, "the next deploy's drain is the agent's to end");
    std::fs::write(shop.dir.path().join("routes.json"), "{\"routes\": [").unwrap();
    shop.clock.advance(Duration::from_secs(60));
    shop.state.report_load(0).unwrap();
    assert!(echoes(&mut visitor).await, "a table that cannot be read says nothing");
    shop.hears(|table| table["access"][0]["protect_production"] = json!(true));
    assert!(closes(visitor).await, "nobody signed in on it");

    shop.hears(|_| {});
    let visitor = shop.open(PRODUCTION, "", true).await;
    shop.hears(|table| table["routes"] = json!([]));
    assert!(closes(visitor).await);
}

/// A browser renews its session every hour with no word to the page, whose socket is the old one's.
#[tokio::test]
async fn a_members_connection_outlasts_the_hour_their_session_is_good_for_and_a_links_ends_with_it() {
    let shop = Shop::new().await;
    let mut member = shop.open(PREVIEW, &shop.member(), true).await;
    let mut guest = shop.open(PREVIEW, &shop.link(), true).await;
    shop.clock.advance(Duration::from_millis(2 * HOUR));
    shop.hears(|_| {});
    assert!(echoes(&mut member).await && echoes(&mut guest).await);
    shop.clock.advance(Duration::from_millis(24 * HOUR));
    shop.state.report_load(0).unwrap();
    assert!(closes(guest).await, "within a minute of the link running out, with no change to the table");
    assert!(echoes(&mut member).await);
}
