use std::io::{Read as _, Write as _};
use std::net::{Ipv4Addr, TcpListener};

use super::*;

/// A host that answers every request with `answer` and then says no more, never closing.
fn host(answer: &'static str) -> String {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, weft_testkit::free_port())).unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    std::thread::spawn(move || {
        let mut open = Vec::new();
        for mut stream in listener.incoming().filter_map(Result::ok) {
            let _ = stream.read(&mut [0; 1024]);
            let _ = stream.write_all(answer.as_bytes());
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
    let failed = fetch(&url, started + Duration::from_millis(100)).unwrap_err();
    assert!(failed.starts_with("cannot fetch"), "{failed}");
    assert!(started.elapsed() < Duration::from_secs(10));
    assert!(FETCH_WITHIN < Duration::from_secs(TAKE_WITHIN_SECONDS));
}
