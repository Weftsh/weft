use std::io::{Read, Write};
use std::net::{IpAddr, Ipv4Addr, TcpListener};

use tower_service::Service as _;
use weft_ports::{WebhookPostError, WebhookPoster};
use weft_testkit::closing::Closing;

use super::HttpWebhooks;
use crate::{PublicOnly, refused_as_private};

fn run(test: impl std::future::Future<Output = ()>) {
    tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap().block_on(test);
}

/// Answers each request with a status chosen from its path, and never follows anyone anywhere.
fn serve() -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://127.0.0.1:{}", listener.local_addr().unwrap().port());
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let mut stream = stream;
            let mut buf = [0_u8; 4096];
            let read = stream.read(&mut buf).unwrap_or(0);
            let text = String::from_utf8_lossy(&buf[..read]);
            let path = text.split_whitespace().nth(1).unwrap_or("/");
            let (status, body): (u16, Vec<u8>) = if path.starts_with("/fail-big") {
                (500, vec![b'x'; 70 * 1024])
            } else if path.starts_with("/fail") {
                (500, Vec::new())
            } else if path.starts_with("/moved") {
                (302, Vec::new())
            } else if path.starts_with("/big") {
                (200, vec![b'y'; 70 * 1024])
            } else if path.starts_with("/cut") {
                let _ = stream.write_all(b"HTTP/1.1 200 X\r\nContent-Length: 10\r\n\r\nabc");
                continue;
            } else {
                (204, Vec::new())
            };
            let head =
                format!("HTTP/1.1 {status} X\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len());
            let _ = stream.write_all(head.as_bytes());
            let _ = stream.write_all(&body);
        }
    });
    base
}

#[test]
fn refuses_a_private_or_local_address() {
    run(async {
        let poster = HttpWebhooks::new().unwrap();
        for url in ["https://127.0.0.1/hook", "http://10.0.0.1/hook", "http://localhost/hook"] {
            let refused = poster.post(url, &[], b"{}").await;
            assert!(matches!(refused, Err(WebhookPostError::Private)), "{url}: {refused:?}");
        }
        let refused = poster.post("not a url", &[], b"{}").await;
        assert!(matches!(refused, Err(WebhookPostError::Failed(_))), "{refused:?}");
    });
}

/// Blocks kept for benchmarking and for protocols, and IPv6 forms that carry an IPv4 address in them. A webhook saved
/// before Weft refused one still names it, and a name taken today may lead to one tomorrow.
#[test]
fn sends_nothing_to_an_address_kept_for_something_else_named_or_resolved() {
    run(async {
        let poster = HttpWebhooks::new().unwrap();
        let named = [
            "https://198.18.0.1",
            "https://192.0.0.192",
            "https://[64:ff9b::a9fe:a9fe]",
            "https://[2002:7f00:1::]",
        ];
        // No address to a URL, so names: the system's resolver, with no DNS, finds the first two addresses for them.
        let resolved = ["http://198.18.1", "http://192.0.192"];
        let mut let_through = Vec::new();
        for url in named.into_iter().chain(resolved) {
            let refused = poster.post(&format!("{url}/hook"), &[], b"{}").await;
            if !matches!(refused, Err(WebhookPostError::Private)) {
                let_through.push(format!("{url}: {refused:?}"));
            }
        }
        for address in ["198.18.0.1", "192.0.0.192", "64:ff9b::a9fe:a9fe", "2002:7f00:1::"] {
            let mut resolver = PublicOnly { trusted: Vec::new().into() };
            let found = resolver.call(address.parse().unwrap()).await;
            if !found.is_err_and(|error| refused_as_private(&error)) {
                let_through.push(format!("a name at {address}"));
            }
        }
        assert!(let_through.is_empty(), "{let_through:#?}");
    });
}

#[test]
fn posts_the_body_and_does_not_follow_a_redirect() {
    run(async {
        let base = serve();
        let poster = HttpWebhooks::trusting(vec![IpAddr::V4(Ipv4Addr::LOCALHOST)]).unwrap();
        let sent = poster.post(&format!("{base}/hook"), &[("webhook-id", "msg_1")], br#"{"ok":true}"#).await;
        assert_eq!(sent, Ok(204));
        let failed = poster.post(&format!("{base}/fail"), &[], b"{}").await;
        assert_eq!(failed, Err(WebhookPostError::Http(500)));
        let moved = poster.post(&format!("{base}/moved"), &[], b"{}").await;
        assert_eq!(moved, Err(WebhookPostError::Http(302)));
    });
}

#[test]
fn a_two_hundred_with_a_body_past_the_limit_still_succeeds() {
    run(async {
        let base = serve();
        let poster = HttpWebhooks::trusting(vec![IpAddr::V4(Ipv4Addr::LOCALHOST)]).unwrap();
        let sent = poster.post(&format!("{base}/big"), &[], b"{}").await;
        assert_eq!(sent, Ok(200), "a chatty 200 must not become a Failed retry");
        let failed = poster.post(&format!("{base}/fail-big"), &[], b"{}").await;
        assert_eq!(failed, Err(WebhookPostError::Http(500)), "a chatty 500 still names its status");
    });
}

/// It read as a delivery that failed, and was sent again until a day was up, to a receiver that had taken it.
#[test]
fn an_answer_that_took_the_event_counts_though_its_body_never_ends() {
    run(async {
        let base = serve();
        let poster = HttpWebhooks::trusting(vec![IpAddr::V4(Ipv4Addr::LOCALHOST)]).unwrap();
        assert_eq!(poster.post(&format!("{base}/cut"), &[], b"{}").await, Ok(200));
    });
}

/// The control plane's own network has names of its own: a delivery's error said which exist.
#[test]
fn a_name_found_nowhere_reads_as_one_found_at_a_private_address() {
    run(async {
        let poster = HttpWebhooks::new().unwrap();
        let mut said = Vec::new();
        for url in ["http://localhost/hook", "http://no..such/hook"] {
            said.push(poster.post(url, &[], b"{}").await.unwrap_err().to_string());
        }
        assert_eq!(said[0], said[1]);
    });
}

/// An address the client refuses to build a request for was kept all the same, its deliveries failing for a day each.
#[test]
fn every_address_a_team_may_keep_is_one_a_request_can_be_sent_to() {
    let mut kept = 0;
    for byte in 0..=u8::MAX {
        for part in ["a/", "a?"] {
            let url = format!("https://hooks.example.com/{part}{}z", char::from(byte));
            if let Ok(url) = weft_domain::WebhookUrl::parse(&url) {
                assert!(hyper::Uri::try_from(url.to_url()).is_ok(), "{url} is kept, and never sent to");
                kept += 1;
            }
        }
    }
    assert!(kept > 300, "{kept} of 512 kept: the characters an address may hold are not refused");
}

/// One kept before a new one had to be as short, and hold nothing a request cannot, is sent to where it can be. Its
/// address is judged as it is sent to, whatever was asked of it when it was named.
#[test]
fn an_address_kept_from_before_is_posted_to_only_where_a_request_can_go() {
    run(async {
        let base = serve();
        let poster = HttpWebhooks::trusting(vec![IpAddr::V4(Ipv4Addr::LOCALHOST)]).unwrap();
        let kept = |rest: &str| weft_domain::WebhookUrl::kept(&format!("https://{rest}")).unwrap().to_url();
        let here = |path: &str| {
            kept(&format!("hooks.example.com{path}")).replace("https://hooks.example.com", &base)
        };
        let long = poster.post(&here(&format!("/hook?token={}", "a".repeat(3_000))), &[], b"{}").await;
        assert_eq!(long, Ok(204));
        for path in ["/a b", "/hook?a=<b>"] {
            let refused = poster.post(&here(path), &[], b"{}").await;
            assert!(matches!(refused, Err(WebhookPostError::Failed(_))), "{path}: {refused:?}");
        }
        assert_eq!(poster.post(&kept("10.0.0.1/hook"), &[], b"{}").await, Err(WebhookPostError::Private));
    });
}

/// A receiver lets go of a connection nothing was sent on for a while, and may do so just as the next event arrives.
#[test]
fn posts_on_no_connection_the_receiver_may_be_closing() {
    run(async {
        let receiver = Closing::after(1, "");
        let poster = HttpWebhooks::trusting(vec![IpAddr::V4(Ipv4Addr::LOCALHOST)]).unwrap();
        for path in ["/1", "/2"] {
            assert_eq!(poster.post(&format!("{}{path}", receiver.url), &[], b"{}").await, Ok(200), "{path}");
        }
        assert_eq!(receiver.arrived(), ["POST /1", "POST /2"]);
    });
}

/// An event lost on the way may have been taken: when to send it again is for whoever keeps the delivery to say.
#[test]
fn an_event_lost_on_the_way_is_not_sent_again() {
    run(async {
        let receiver = Closing::after(0, "");
        let poster = HttpWebhooks::trusting(vec![IpAddr::V4(Ipv4Addr::LOCALHOST)]).unwrap();
        let lost = poster.post(&format!("{}/hook", receiver.url), &[], b"{}").await;
        assert!(matches!(lost, Err(WebhookPostError::Failed(_))), "{lost:?}");
        assert_eq!(receiver.arrived(), ["POST /hook"]);
    });
}
