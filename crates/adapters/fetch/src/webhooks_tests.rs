use std::io::{Read, Write};
use std::net::{IpAddr, Ipv4Addr, TcpListener};

use weft_ports::{WebhookPostError, WebhookPoster};

use super::HttpWebhooks;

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
