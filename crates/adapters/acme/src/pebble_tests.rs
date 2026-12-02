//! The contract against Pebble, Let's Encrypt's test authority: real ACME, real HTTP-01 checks over the
//! network, nothing issued that a browser would trust. On demand, as other real vendors' contracts are:
//!
//! ```sh
//! go install github.com/letsencrypt/pebble/v2/cmd/pebble@latest
//! cd "$(go env GOMODCACHE)"/github.com/letsencrypt/pebble/v2@*/ && \
//!   PEBBLE_VA_NOSLEEP=1 PEBBLE_WFE_NONCEREJECT=0 ~/go/bin/pebble -config test/config/pebble-config.json &
//! WEFT_PEBBLE_ROOT="$(go env GOMODCACHE)"/github.com/letsencrypt/pebble/v2@<version>/test/certs/pebble.minica.pem \
//!   cargo nextest run -p weft-adapter-acme --features pebble -j 1
//! ```
//!
//! Pebble checks each challenge at `http://localhost:5002/.well-known/acme-challenge/<token>`, which each
//! test serves from its board (so the tests take turns: `-j 1`).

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
    // Each test has an account of its own, as a fresh server would.
    let dir = Box::leak(Box::new(TempDir::new("acme-account")));
    let authority =
        AcmeAuthority::new("https://localhost:14000/dir", dir.path().join("account.json")).trusting(root);
    (authority, board)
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
