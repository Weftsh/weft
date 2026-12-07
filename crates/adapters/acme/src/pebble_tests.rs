//! The contract against Pebble, Let's Encrypt's test authority: real ACME, real HTTP-01 and DNS-01 checks over
//! the network, nothing issued that a browser would trust. On demand, as other real vendors' contracts are
//! (`.github/workflows/pebble.yml` runs it):
//!
//! ```sh
//! go install github.com/letsencrypt/pebble/v2/cmd/pebble@v2.10.3
//! cd "$(go env GOMODCACHE)"/github.com/letsencrypt/pebble/v2@v2.10.3/ && PEBBLE_VA_NOSLEEP=1 PEBBLE_WFE_NONCEREJECT=0 \
//!   ~/go/bin/pebble -config test/config/pebble-config.json -dnsserver 127.0.0.1:8053 &
//! WEFT_PEBBLE_ROOT="$(go env GOMODCACHE)"/github.com/letsencrypt/pebble/v2@v2.10.3/test/certs/pebble.minica.pem \
//!   cargo nextest run -p weft-adapter-acme --features pebble --test-threads 1
//! ```
//!
//! Pebble asks DNS at 127.0.0.1:8053, its own lookups over TCP, which each test answers over UDP and TCP from its
//! board: every name is this machine, and the TXT values at a name are those the board publishes. It checks each
//! HTTP-01 challenge at `http://localhost:5002/.well-known/acme-challenge/<token>`, which each test serves from its
//! board too (so the tests take turns: `--test-threads 1`).

use std::sync::Arc;

use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::routing::get;
use weft_testkit::TempDir;
use weft_testkit::certificate_authority::ChallengeBoard;

use super::*;

async fn answer(
    State(board): State<Arc<ChallengeBoard>>,
    Path(token): Path<String>,
) -> Result<String, StatusCode> {
    board.answer(&token).ok_or(StatusCode::NOT_FOUND)
}

async fn make() -> (AcmeAuthority, Arc<ChallengeBoard>) {
    let root =
        std::env::var("WEFT_PEBBLE_ROOT").expect("WEFT_PEBBLE_ROOT: Pebble's test/certs/pebble.minica.pem");
    let board = Arc::new(ChallengeBoard::for_host("localhost"));
    let app = axum::Router::new()
        .route("/.well-known/acme-challenge/{token}", get(answer))
        .with_state(Arc::clone(&board));
    let listener =
        tokio::net::TcpListener::bind("127.0.0.1:5002").await.expect("port 5002, where Pebble checks");
    tokio::spawn(async move { axum::serve(listener, app).await });
    let dns = tokio::net::UdpSocket::bind("127.0.0.1:8053").await.expect("port 8053, where Pebble asks DNS");
    tokio::spawn(answer_dns(dns, Arc::clone(&board)));
    // Pebble's own lookups (the host it checks HTTP-01 at, the TXT values) go over TCP.
    let tcp =
        std::net::TcpListener::bind("127.0.0.1:8053").expect("port 8053 over TCP, where Pebble asks DNS");
    let shared = Arc::clone(&board);
    std::thread::spawn(move || answer_dns_over_tcp(&tcp, &shared));
    // Each test has an account of its own, as a fresh server would.
    let dir = Box::leak(Box::new(TempDir::new("acme-account")));
    let authority =
        AcmeAuthority::new("https://localhost:14000/dir", dir.path().join("account.json")).trusting(root);
    (authority, board)
}

/// Answers Pebble's DNS questions from `board`: an A record of 127.0.0.1 for every name, the board's TXT values,
/// and nothing else.
async fn answer_dns(socket: tokio::net::UdpSocket, board: Arc<ChallengeBoard>) {
    let mut buffer = [0_u8; 512];
    loop {
        let Ok((length, from)) = socket.recv_from(&mut buffer).await else { continue };
        if let Some(answer) = dns_answer(&buffer[..length], &board) {
            let _sent = socket.send_to(&answer, from).await;
        }
    }
}

/// The same answers over TCP, each message after its length in two bytes, as many as a connection asks.
fn answer_dns_over_tcp(listener: &std::net::TcpListener, board: &ChallengeBoard) {
    use std::io::{Read, Write};
    for stream in listener.incoming() {
        let Ok(mut stream) = stream else { continue };
        let mut length = [0_u8; 2];
        while stream.read_exact(&mut length).is_ok() {
            let mut query = vec![0_u8; usize::from(u16::from_be_bytes(length))];
            let Some(answer) = stream.read_exact(&mut query).ok().and_then(|()| dns_answer(&query, board))
            else {
                break;
            };
            let size = u16::try_from(answer.len()).unwrap().to_be_bytes();
            if stream.write_all(&[&size[..], &answer].concat()).is_err() {
                break;
            }
        }
    }
}

fn dns_answer(query: &[u8], board: &ChallengeBoard) -> Option<Vec<u8>> {
    let (mut at, mut labels) = (12, Vec::new());
    loop {
        let length = usize::from(*query.get(at)?);
        at += 1;
        if length == 0 {
            break;
        }
        labels.push(std::str::from_utf8(query.get(at..at + length)?).ok()?.to_ascii_lowercase());
        at += length;
    }
    let kind = u16::from_be_bytes([*query.get(at)?, *query.get(at + 1)?]);
    let records: Vec<Vec<u8>> = match kind {
        1 => vec![vec![127, 0, 0, 1]],
        16 => board
            .txt(&labels.join("."))
            .into_iter()
            .map(|value| [&[u8::try_from(value.len()).unwrap()][..], value.as_bytes()].concat())
            .collect(),
        _ => Vec::new(),
    };
    let mut answer = query.get(..2)?.to_vec();
    answer.extend([0x84, 0x00, 0, 1]);
    answer.extend(u16::try_from(records.len()).unwrap().to_be_bytes());
    answer.extend([0, 0, 0, 0]);
    answer.extend(query.get(12..at + 4)?);
    for record in records {
        answer.extend([0xC0, 0x0C]);
        answer.extend(kind.to_be_bytes());
        answer.extend([0, 1, 0, 0, 0, 0]);
        answer.extend(u16::try_from(record.len()).unwrap().to_be_bytes());
        answer.extend(record);
    }
    Some(answer)
}

fn run<F: std::future::Future>(future: F) -> F::Output {
    tokio::runtime::Builder::new_multi_thread().enable_all().build().unwrap().block_on(future)
}

weft_testkit::certificate_authority_contract!(async make(), run);

#[test]
fn keeps_its_account_for_the_next_certificate() {
    run(async {
        let (authority, board) = make().await;
        authority.issue("localhost", board.as_ref()).await.unwrap();
        let kept = std::fs::read(&authority.account_file).unwrap();
        let again = AcmeAuthority::new("https://localhost:14000/dir", authority.account_file.clone())
            .trusting(authority.root.clone().unwrap());
        again.issue("localhost", board.as_ref()).await.unwrap();
        assert_eq!(std::fs::read(&authority.account_file).unwrap(), kept, "a second account was made");
    });
}
