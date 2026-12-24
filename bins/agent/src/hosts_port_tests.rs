//! The server host on a port another program holds as it starts: another agent's app, or an agent's own check that the
//! port was free, kept open for a moment by a program another thread was starting (`specs/tla/AppPorts.tla`).

use weft_testkit::listener;

use super::running_tests::{Host, bun, engines};

/// The server host's commands: on Node, and on Bun or what stands in for it.
fn commands() -> impl Iterator<Item = &'static str> {
    std::iter::once("node").chain(engines().map(bun))
}

/// It took whatever answered for a server the app had started, and ended with status 0 and not a word: the deploy that
/// failed for it had no reason in its log, and a test's host was waited for in vain (issue 733).
#[test]
fn a_server_host_whose_port_stays_taken_says_so_and_fails() {
    for command in commands() {
        let held = listener();
        let port = held.local_addr().unwrap().port();
        let mut host = Host::server_at(port, command, "export default { fetch: () => new Response('app') };");
        host.until("it ends", |host| host.ended().is_some());
        assert!(host.said().contains("EADDRINUSE"), "{command}: {}", host.said());
        assert_ne!(host.ended(), Some(0), "{command}");
    }
}

/// An app that keeps its process going, as a pool of database connections does, never listened once something else had
/// answered on its port for a moment.
#[test]
fn a_server_host_listens_once_what_answered_on_its_port_has_let_go() {
    let app = "setInterval(() => undefined, 1000); export default { fetch: () => new Response('the app') };";
    for command in commands() {
        let passing = listener();
        let port = passing.local_addr().unwrap().port();
        let mut host = Host::server_at(port, command, app);
        // The host's own look at the port.
        let _looked = passing.accept().unwrap();
        drop(passing);
        host.until("it serves", |host| host.serves());
        assert!(host.get("", "/").contains("the app"), "{command}: {}", host.said());
    }
}

/// A server the host does not see start, of HTTP/2 here, is left to serve, and to end as it means to: the host never
/// takes the port up after it, which would keep a stopped app running.
#[test]
fn a_server_the_app_started_some_other_way_serves_and_ends_by_itself() {
    let app = "import http2 from 'node:http2';
        const server = http2.createServer((req, res) => res.end()).listen(process.env.PORT, '127.0.0.1');
        setTimeout(() => server.close(), 1500);
        export default { fetch: () => new Response('not this one') };";
    let mut host = Host::server("node", app, &[]);
    host.until("it ends", |host| host.ended().is_some());
    assert_eq!(host.ended(), Some(0), "{}", host.said());
    assert_eq!(host.said(), "");
}
