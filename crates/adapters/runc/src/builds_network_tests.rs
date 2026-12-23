//! A build command reaches no app on its server, nor anything else on its loopback, but for the proxy the server
//! reaches the internet through, on its port alone (decision 0166).

use std::net::{Ipv4Addr, TcpListener};
use std::time::Duration;

use super::tests::{Fixture, fixture};
use crate::network::attacks::{ASK, came_to, free_app_port, metadata, refused_every_metadata_address};

/// Tries each `host:port` it is given and says, a line each, whether it reached it.
const TRY: &str = "\
import socket, sys
for target in sys.argv[1:]:
    host, _, port = target.rpartition(':')
    try:
        socket.create_connection((host, int(port)), timeout=3).close()
        print(target, 'reached', flush=True)
    except OSError:
        print(target, 'refused', flush=True)
";

#[test]
fn a_build_reaches_no_app_and_only_the_proxy_the_server_names() {
    reaches_only_the_proxy(fixture());
}

/// A command `fixture` runs reaches neither an app's port nor what else the server keeps on its loopback, and reaches
/// the proxy the server names.
pub(crate) fn reaches_only_the_proxy(mut fixture: Fixture) {
    let app = TcpListener::bind((Ipv4Addr::LOCALHOST, free_app_port())).unwrap();
    let app = app.local_addr().unwrap().port();
    let proxy = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let proxy = proxy.local_addr().unwrap().port();
    let private = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let private = private.local_addr().unwrap().port();
    fixture.runner.passed = vec![("HTTPS_PROXY".to_owned(), format!("http://127.0.0.1:{proxy}/"))];
    let checkout = fixture.checkout("rev_1");
    std::fs::write(checkout.join("try.py"), TRY).unwrap();
    let targets = [format!("127.0.0.1:{app}"), format!("127.0.0.1:{private}"), format!("127.0.0.1:{proxy}")];
    let command = format!("python3 try.py {}", targets.join(" "));
    let outcome = fixture.run_in(&checkout, &command, Duration::from_secs(60));
    let output = outcome.output_tail;
    assert!(outcome.succeeded, "{output}");
    assert_eq!(came_to(&output, &targets[0]).as_deref(), Some("refused"), "an app's port:\n{output}");
    assert_eq!(came_to(&output, &targets[1]).as_deref(), Some("refused"), "the server's own:\n{output}");
    assert_eq!(came_to(&output, &targets[2]).as_deref(), Some("reached"), "the server's proxy:\n{output}");
}

#[test]
fn a_build_never_reaches_a_clouds_metadata_service() {
    reaches_no_metadata_service(&fixture());
}

/// A command `fixture` runs asks every address a cloud's metadata service answers at, and its own network refuses
/// each.
pub(crate) fn reaches_no_metadata_service(fixture: &Fixture) {
    let checkout = fixture.checkout("rev_1");
    std::fs::write(checkout.join("ask.py"), ASK).unwrap();
    let command = format!("python3 ask.py {}", metadata().join(" "));
    let outcome = fixture.run_in(&checkout, &command, Duration::from_secs(60));
    assert!(outcome.succeeded, "{}", outcome.output_tail);
    refused_every_metadata_address(&outcome.output_tail);
}
