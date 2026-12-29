use std::io::{BufRead, BufReader, Write};
use std::net::{Ipv4Addr, TcpListener};
use std::sync::mpsc;

use weft_testkit::closing::Closing;
use weft_testkit::uptime_probe::serve_canned_checks;

use super::*;

fn run(test: impl Future<Output = ()>) {
    tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap().block_on(test);
}

const LOCALHOST: IpAddr = IpAddr::V4(Ipv4Addr::LOCALHOST);

/// The contract against a host on this machine, which only this test's probe trusts.
async fn on_this_machine() -> ((HttpProbe, String), ()) {
    ((HttpProbe::trusting(vec![LOCALHOST], Duration::from_secs(5)).unwrap(), serve_canned_checks()), ())
}

weft_testkit::uptime_probe_contract!(async on_this_machine(), run);

/// The attack: a project whose name leads to the control plane's own machine, by address or by a name that
/// resolves to it. The probe the control plane uses never connects.
#[test]
fn never_checks_its_own_machine() {
    run(async {
        let port = serve_canned_checks().rsplit(':').next().unwrap().to_owned();
        let probe = HttpProbe::new().unwrap();
        for host in ["127.0.0.1", "localhost"] {
            let found = probe.check(&format!("http://{host}:{port}/")).await;
            assert!(
                matches!(&found, Found::Failed { why, .. } if why.contains("private")),
                "{host}: {found:?}"
            );
        }
    });
}

/// Takes the head of one request, sends it back on `heads`, and answers 204 (or nothing at all if `silent`).
fn one_request(silent: bool) -> (String, mpsc::Receiver<String>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap().to_string();
    let (heads, received) = mpsc::channel();
    std::thread::spawn(move || {
        let Ok((mut stream, _)) = listener.accept() else { return };
        let mut reader = BufReader::new(stream.try_clone().unwrap());
        let mut head = String::new();
        let mut line = String::new();
        while reader.read_line(&mut line).is_ok_and(|n| n > 2) {
            head.push_str(&line);
            line.clear();
        }
        let _ = heads.send(head);
        if silent {
            std::thread::sleep(Duration::from_secs(3));
        } else {
            let _ = stream.write_all(b"HTTP/1.1 204 No Content\r\nConnection: close\r\n\r\n");
        }
    });
    (address, received)
}

#[test]
fn gives_up_on_a_host_that_never_answers() {
    run(async {
        let (address, _) = one_request(true);
        let probe = HttpProbe::trusting(vec![LOCALHOST], Duration::from_secs(1)).unwrap();
        let found = probe.check(&format!("http://{address}/")).await;
        assert!(
            matches!(&found, Found::Failed { why, .. } if why == "no answer within 1 second"),
            "{found:?}"
        );
    });
}

/// `WEFT_UPTIME_VIA`: the check goes to the one address, asking for production by its name.
#[test]
fn sends_every_check_to_one_address_with_productions_name() {
    run(async {
        let (address, heads) = one_request(false);
        let probe = HttpProbe::via(&format!("http://{address}")).unwrap();
        let found = probe.check("https://shop.weft.sh/").await;
        assert_eq!(found, Found::Answered { status: 204, took_ms: found.took_ms() });
        let head = heads.recv().unwrap().to_ascii_lowercase();
        assert!(head.starts_with("get / http/1.1"), "{head}");
        assert!(head.contains("host: shop.weft.sh\r\n"), "{head}");
        assert!(head.contains("user-agent: weft-uptime/1\r\n"), "{head}");
    });
}

#[test]
fn takes_only_an_address_to_send_checks_to() {
    for via in ["https://127.0.0.1:8080", "http://router.internal:8080", "127.0.0.1:8080", "nonsense"] {
        assert!(HttpProbe::via(via).is_err(), "{via}");
    }
    assert!(HttpProbe::via("http://127.0.0.1:8080").is_ok());
}

/// A server's router, asked at its own address by a probe made from `WEFT_UPTIME_VIA`'s: the request goes to that
/// address, not to `via`, and the address `via` named is still trusted.
#[test]
fn asks_each_address_itself_once_direct() {
    run(async {
        let (address, heads) = one_request(false);
        let probe = HttpProbe::via("http://127.0.0.1:1").unwrap().direct();
        let found = probe.check(&format!("http://{address}/")).await;
        assert_eq!(found, Found::Answered { status: 204, took_ms: found.took_ms() });
        let head = heads.recv().unwrap().to_ascii_lowercase();
        assert!(head.contains(&format!("host: {address}\r\n")), "{head}");
        let public_only = HttpProbe::new().unwrap().direct();
        let found = public_only.check(&format!("http://{address}/")).await;
        assert!(matches!(&found, Found::Failed { why, .. } if why.contains("private")), "{found:?}");
    });
}

/// An app that lets go of an idle connection just as the next check arrives on it is up: it read as down.
#[test]
fn checks_on_no_connection_the_app_may_be_closing() {
    run(async {
        let app = Closing::after(1, "");
        let probe = HttpProbe::trusting(vec![LOCALHOST], Duration::from_secs(5)).unwrap();
        for path in ["/1", "/2"] {
            let found = probe.check(&format!("{}{path}", app.url)).await;
            assert_eq!(found, Found::Answered { status: 200, took_ms: found.took_ms() }, "{path}");
        }
        assert_eq!(app.arrived(), ["GET /1", "GET /2"]);
    });
}
