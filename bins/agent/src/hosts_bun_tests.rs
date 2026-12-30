//! The hosts where Bun runs a part of a project: the Bun beside a function host on Node (decision 0159), and the functions
//! beside a server of `Bun.serve`'s (decision 0136).

use std::io::Read;
use std::time::Duration;

use weft_testkit::time_that_ran::Limit;

use super::running_tests::{Host, answer, engines, head, leave};

const THROWS: &str = "export default (req, res) => {
      setTimeout(() => { throw new Error('nobody caught this'); }, 1);
    };";
const PLAIN: &str = "export const GET = () => new Response(`process ${process.pid}`);";

/// A Bun on its way out takes no more requests; the next one asked for starts another at once.
#[test]
fn a_bun_ended_by_an_exception_is_followed_by_another_at_once() {
    for bun in engines() {
        let host =
            Host::output(bun, &[("throws", THROWS, true), ("plain", PLAIN, true), ("node", PLAIN, false)]);
        let process = |name: &str| {
            let answered = host.get(name, &format!("/api/{name}"));
            assert!(answered.starts_with("HTTP/1.1 200"), "{bun}: {answered}{}", host.said());
            answered.split("process ").nth(1).unwrap().to_owned()
        };
        let (first, node) = (process("plain"), process("node"));
        assert_ne!(first, node);
        let failed = host.get("throws", "/api/throws");
        assert!(failed.starts_with("HTTP/1.1 500"), "{bun}: {failed}{}", host.said());
        assert_ne!(process("plain"), first, "{bun}: another Bun answers");
        assert_eq!(process("node"), node, "the functions on Node go on");
    }
}

/// A Bun that ends in the middle of an answer cuts it off: its visitor, told nothing, waited for the rest for ever, and
/// what never ends holds its place in the host. One who leaves ends nothing, as beside no Bun.
#[test]
fn an_answer_whose_bun_ends_half_way_is_cut_off_and_one_left_goes_on() {
    let streams = "const told = [];
        export const GET = (request) => {
          if (request.url.endsWith('?told')) return new Response(`told ${told}.`);
          let left = 400;
          return new Response(new ReadableStream({
            pull(stream) {
              if (request.url.endsWith('?half')) return left-- === 400 ? stream.enqueue(new Uint8Array(3)) : new Promise(() => {});
              if (left-- > 0) return stream.enqueue(new Uint8Array(65536));
              told.push('saved');
              stream.close();
            },
          }));
        };";
    let ends = "export const POST = () => process.kill(process.pid, 'SIGKILL');";
    for bun in engines() {
        let mut host = Host::output(bun, &[("streams", streams, true), ("ends", ends, true)]);
        let mut visitor = host.send(&head("GET", "/api/streams", "streams", ""));
        visitor.read_exact(&mut [0]).unwrap();
        leave(&visitor);
        host.until("the rest is made", |host| host.get("streams", "/?told").contains("told saved."));
        assert!(!host.said().contains("on Bun"), "{bun}, nothing to log: {}", host.said());

        let mut waiting = host.send(&head("GET", "/api/streams?half", "streams", ""));
        waiting.read_exact(&mut [0]).unwrap();
        // Asked with an upload still on its way, which may not cost its visitor the answer.
        let upload = head("POST", "/api/ends", "ends", "Content-Length: 1000\r\n") + "abc";
        let ended = answer(host.send(&upload));
        assert!(ended.starts_with("HTTP/1.1 502") && ended.contains("logs say why"), "{bun}: {ended}");
        let limit = Limit::of(Duration::from_secs(10));
        let half = answer(waiting);
        assert!(!limit.is_over(), "{bun}: its visitor went on waiting");
        assert!(!half.ends_with("0\r\n\r\n"), "{bun}, nothing says it is whole: {half}");
        assert!(host.said().contains("function api/streams on Bun"), "{bun}: {}", host.said());
        host.until("another Bun answers", |host| host.get("streams", "/?told").contains("told ."));
    }
}

/// A visitor who leaves an upload half way, a phone that loses its signal say, ends their own request and nothing else:
/// it ended the whole server, its app and every function.
#[test]
fn an_upload_left_half_way_leaves_the_server_and_its_functions_running() {
    let app = "export default { fetch: () => new Response('the app') };";
    let takes = "let [began, left] = [0, 0];
        export const GET = () => new Response(`began ${began}, left ${left}`);
        export const POST = async (request) => {
          began += 1;
          try {
            return new Response(`took ${(await request.text()).length}`);
          } catch {
            left += 1;
            return new Response('');
          }
        };";
    for engine in engines() {
        let mut host = Host::on_bun(engine, app, &[("takes", 0.0, takes)]);
        let whole = head("POST", "/api/takes", "takes", "Content-Length: 5\r\n") + "whole";
        assert!(answer(host.send(&whole)).contains("took 5"), "{engine}: {}", host.said());
        let half = host.send(&(head("POST", "/api/takes", "takes", "Content-Length: 1000\r\n") + "abc"));
        host.until("it is taken", |host| host.get("takes", "/api/takes").contains("began 2, left 0"));
        leave(&half);
        host.until("the function is told", |host| host.get("takes", "/api/takes").contains("left 1"));
        leave(&host.send(&(head("POST", "/api/none", "none", "Transfer-Encoding: chunked\r\n") + "3\r\nab")));
        assert!(host.get("", "/").contains("the app"), "{engine}: {}", host.said());
        assert!(answer(host.send(&whole)).contains("took 5"), "{engine}: {}", host.said());
    }
}
