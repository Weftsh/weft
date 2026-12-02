//! The `ImageFetcher` contract: `weft_testkit::image_fetcher_contract!(async make(), run)`, where `make` gives
//! `((fetcher, base), guard)` and `base` is a host that answers as `canned` says (`serve_canned` starts one
//! on this machine).

use std::io::{BufRead, BufReader, Write};

use weft_domain::RemoteUrl;
use weft_ports::{FetchError, ImageFetcher};

use crate::image_optimizer::TINY_PNG;

/// What the host behind `base` answers for `path`: status, `Location` (for a redirect), body.
pub fn canned(path: &str) -> (u16, Option<&'static str>, Vec<u8>) {
    match path {
        "/ok.png" => (200, None, TINY_PNG.to_vec()),
        "/big" => (200, None, vec![7; 64]),
        "/moved" => (302, Some("/ok.png"), Vec::new()),
        _ => (404, None, b"no such image".to_vec()),
    }
}

/// Starts a host on 127.0.0.1 that answers as `canned` says, for the life of the test process; its base URL.
pub fn serve_canned() -> String {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let mut stream = stream;
            let mut line = String::new();
            let _ = BufReader::new(&stream).read_line(&mut line);
            let path = line.split_whitespace().nth(1).unwrap_or("/").to_owned();
            let (status, location, body) = canned(&path);
            let location = location.map_or_else(String::new, |l| format!("Location: {l}\r\n"));
            let head = format!(
                "HTTP/1.1 {status} X\r\n{location}Content-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            );
            let _ = stream.write_all(head.as_bytes()).and_then(|()| stream.write_all(&body));
        }
    });
    base
}

fn at(base: &str, path: &str) -> RemoteUrl {
    RemoteUrl::parse(&format!("{base}{path}")).unwrap()
}

pub async fn fetches_what_a_url_answers(subject: &(impl ImageFetcher, String)) {
    let (fetcher, base) = subject;
    assert_eq!(fetcher.fetch(&at(base, "/ok.png"), 1 << 20).await.unwrap(), TINY_PNG);
}

pub async fn refuses_a_body_over_the_limit(subject: &(impl ImageFetcher, String)) {
    let (fetcher, base) = subject;
    let refused = fetcher.fetch(&at(base, "/big"), 32).await;
    assert!(matches!(refused, Err(FetchError::TooLarge(_, 32))), "{refused:?}");
}

pub async fn follows_no_redirect_and_says_what_was_answered(subject: &(impl ImageFetcher, String)) {
    let (fetcher, base) = subject;
    let moved = fetcher.fetch(&at(base, "/moved"), 1 << 20).await;
    assert!(matches!(moved, Err(FetchError::Status(_, 302))), "{moved:?}");
    let missing = fetcher.fetch(&at(base, "/missing.png"), 1 << 20).await;
    assert!(matches!(missing, Err(FetchError::Status(_, 404))), "{missing:?}");
}

/// The attack: a deployment's patterns naming the server's own network, or a cloud's metadata service.
pub async fn never_reaches_a_private_address(subject: &(impl ImageFetcher, String)) {
    let (fetcher, _) = subject;
    for url in
        ["http://10.0.0.1/a.png", "http://169.254.169.254/latest/meta-data/", "http://192.168.1.1/a.png"]
    {
        let refused = fetcher.fetch(&RemoteUrl::parse(url).unwrap(), 1 << 20).await;
        assert!(matches!(refused, Err(FetchError::Private(_))), "{url}: {refused:?}");
    }
}

#[macro_export]
macro_rules! image_fetcher_contract {
    (async $make:expr, $run:path) => {
        mod image_fetcher_contract {
            #[allow(unused_imports)]
            use super::*;
            $crate::__contract_cases!(image_fetcher; async $make, $run; fetches_what_a_url_answers,
                refuses_a_body_over_the_limit,
                follows_no_redirect_and_says_what_was_answered,
                never_reaches_a_private_address);
        }
    };
    ($make:expr) => {
        mod image_fetcher_contract {
            #[allow(unused_imports)]
            use super::*;
            $crate::__contract_cases!(image_fetcher; sync $make; fetches_what_a_url_answers,
                refuses_a_body_over_the_limit,
                follows_no_redirect_and_says_what_was_answered,
                never_reaches_a_private_address);
        }
    };
}
