use std::io::{Read as _, Write as _};
use std::net::{Ipv4Addr, TcpListener};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use weft_adapter_crypto::Ed25519Signer;
use weft_ports::Signer;

use super::*;

/// A host that answers every request with `answer` and then says no more, never closing.
fn host(answer: &'static str) -> String {
    answers(move |_| answer.into())
}

/// A host that answers each request with what `answer` says to it, and leaves the connection open.
fn answers(answer: impl Fn(&str) -> Vec<u8> + Send + 'static) -> String {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, weft_testkit::free_port())).unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    std::thread::spawn(move || {
        let mut open = Vec::new();
        for mut stream in listener.incoming().filter_map(Result::ok) {
            let mut request = [0; 1024];
            let read = stream.read(&mut request).unwrap_or(0);
            let _ = stream.write_all(&answer(&String::from_utf8_lossy(&request[..read])));
            open.push(stream);
        }
    });
    url
}

#[test]
fn a_host_that_is_down_is_one_to_ask_again() {
    let url = host("HTTP/1.1 503 Service Unavailable\r\ncontent-length: 0\r\n\r\n");
    let failed = fetch_checked(&url, "1.4.0", "ed25519:00").unwrap_err();
    assert!(matches!(&failed, NotMoved::ForNow(why) if why.contains("answered 503")), "{failed:?}");
}

/// The control plane gives a server ten minutes to be heard of on a release: a host that begins and never ends is said
/// to have failed before then.
#[test]
fn a_host_that_stops_half_way_is_given_up_in_time_to_say_so() {
    let url = host("HTTP/1.1 200 OK\r\ncontent-length: 1000\r\n\r\nhalf of it");
    let started = Instant::now();
    let failed = fetch(&url, started + Duration::from_millis(100), false).unwrap_err();
    assert!(failed.starts_with("cannot fetch"), "{failed}");
    assert!(started.elapsed() < Duration::from_secs(10));
    assert!(FETCH_WITHIN < Duration::from_secs(TAKE_WITHIN_SECONDS));
}

/// A list and a signature that are not each other's, one of them from a cache or from the release as it was a moment
/// before: a second look, past any cache, puts it right. The same twice is what the release has.
#[test]
fn a_list_and_a_signature_that_do_not_match_are_looked_at_once_more() {
    let (weft, archive) = (Ed25519Signer::ephemeral(), b"archive".to_vec());
    let list =
        |archive: &[u8]| format!("{}  weft-1.4.0-{}.tar.gz\n", sha256_hex(archive), target()).into_bytes();
    // The archive whose list each answer is, by whether the request goes past caches and how many lists came before it.
    let of_a_cache: fn(bool, usize) -> &'static [u8] =
        |past_caches, _| if past_caches { b"archive" } else { b"before" };
    let another_each_time: fn(bool, usize) -> &'static [u8] =
        |_, nth| if nth == 0 { b"before" } else { b"after" };
    let another_for_good: fn(bool, usize) -> &'static [u8] = |_, _| b"before";
    for (answered, is_as_it_should) in [
        (of_a_cache, (|fetched| fetched.is_ok()) as fn(&Result<Vec<u8>, NotMoved>) -> bool),
        (another_each_time, |fetched| matches!(fetched, Err(NotMoved::ForNow(_)))),
        (another_for_good, |fetched| matches!(fetched, Err(NotMoved::ForGood(_)))),
    ] {
        let (lists, signature, archive) =
            (Arc::new(AtomicUsize::new(0)), weft.sign(&list(&archive)), archive.clone());
        let counted = lists.clone();
        let url = answers(move |request| {
            let past_caches = request.to_lowercase().contains("cache-control: no-cache\r\n");
            let body = match request.split(' ').nth(1).and_then(|path| path.rsplit('/').next()) {
                Some("SHA256SUMS") => list(answered(past_caches, counted.fetch_add(1, Ordering::SeqCst))),
                Some("SHA256SUMS.sig") => signature.clone(),
                _ => archive.clone(),
            };
            let head =
                format!("HTTP/1.1 200 OK\r\ncontent-length: {}\r\nconnection: close\r\n\r\n", body.len());
            [head.as_bytes(), &body].concat()
        });
        let fetched = fetch_checked(&url, "1.4.0", &weft.public_key());
        assert!(is_as_it_should(&fetched), "{fetched:?}");
        assert_eq!(lists.load(Ordering::SeqCst), 2);
    }
}
