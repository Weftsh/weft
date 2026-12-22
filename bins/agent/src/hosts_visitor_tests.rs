//! What a visitor's connection does to a web-standard handler's answer (decision 0023), in each place Weft runs one: a
//! function in the function host, a function beside a server on Bun, and a server's own `fetch` in the server host.

use std::io::Read;

use super::running_tests::{Host, answer, engines, head, leave};

/// `handler`, the source of a function called `handler` that takes a `Request`, in each place, and what each is called.
fn everywhere(handler: &str) -> Vec<(String, &'static str, Host)> {
    let function = format!("{handler}\nexport const GET = handler, HEAD = handler;");
    let app = format!("{handler}\nexport default {{ fetch: handler }};");
    let api = [("it", 0.0, function.as_str())];
    let mut hosts = vec![("the server host".to_owned(), "", Host::server("node", &app, &[]))];
    for engine in engines() {
        hosts.push((format!("the function host on {engine}"), "it", Host::functions(engine, &api)));
        let other = "export default { fetch: () => new Response('the app') };";
        hosts.push((format!("beside Bun.serve on {engine}"), "it", Host::on_bun(engine, other, &api)));
    }
    hosts
}

/// Asks for `target` and leaves once the answer has begun.
fn begin_and_leave(host: &Host, target: &str, name: &str) {
    let mut visitor = host.send(&head("GET", target, name, ""));
    visitor.read_exact(&mut [0]).unwrap();
    leave(&visitor);
}

/// A slow phone, or somebody meaning harm, asks for a large answer and takes none of it: what is not taken is not made.
/// The host read the whole stream into the memory every function of the project shares.
#[test]
fn an_answer_is_made_no_faster_than_its_visitor_takes_it() {
    let large = "let made = 0;
        const handler = (request) => request.url.endsWith('?made')
          ? new Response(`made ${made}`)
          : new Response(new ReadableStream({
              pull(stream) { made += 1; made > 1000 ? stream.close() : stream.enqueue(new Uint8Array(65536)); },
            }));";
    for (place, name, mut host) in everywhere(large) {
        let _unread = host.send(&head("GET", "/api/it", name, ""));
        let (mut last, mut same) = (0, 0);
        host.until("it stops making more", |host| {
            let said = host.get(name, "/api/it?made");
            let made = said.split("made ").nth(1).and_then(|made| made.lines().next()?.parse().ok()).unwrap();
            same = if made > 0 && made == last { same + 1 } else { 0 };
            last = made;
            same > 10
        });
        // What the kernel holds of it between the two, 10 MB a connection at most, is not the host's.
        assert!(last < 500, "{place}: {last} pieces of 64 KB made for a visitor who took none");
    }
}

/// A visitor who leaves an event stream or an AI's answer: the function is told both ways a web handler can be, so its
/// timers and the model it calls stop. Nothing of it is a failure to log.
#[test]
fn a_function_is_told_its_visitor_left_and_its_answer_is_cancelled() {
    let events = "const told = [];
        const handler = (request) => {
          if (request.url.endsWith('?told')) return new Response(`told ${told.sort()}`);
          request.signal.addEventListener('abort', () => told.push('aborted'));
          return new Response(new ReadableStream({
            start(stream) { stream.enqueue(new TextEncoder().encode('data: 1\\n\\n')); },
            cancel() { told.push('cancelled'); },
          }));
        };";
    for (place, name, mut host) in everywhere(events) {
        begin_and_leave(&host, "/api/it", name);
        host.until(&format!("{place} tells it"), |host| {
            host.get(name, "/api/it?told").contains("told aborted,cancelled")
        });
        assert!(!host.said().contains("failed"), "{place}: {}", host.said());
    }
}

/// A function past its time limit has nobody waiting for it either: Weft has answered, or cut its answer off.
#[test]
fn a_function_past_its_limit_is_told_nobody_waits_for_it() {
    let slow = "await new Promise((resolve) => setTimeout(resolve, 80));
        const told = [];
        export const GET = async (request) => {
          if (request.url.endsWith('?told')) return new Response(`told ${told}`);
          const over = new Promise((resolve) => {
            request.signal.aborted ? resolve() : request.signal.addEventListener('abort', resolve);
          });
          if (request.url.endsWith('?begun')) {
            over.then(() => told.push('begun'));
            return new Response(new ReadableStream({ start: (stream) => stream.enqueue(new Uint8Array(3)) }));
          }
          await over;
          told.push('late');
          return new Response('nobody reads this');
        };";
    for engine in engines() {
        let mut host = Host::functions(engine, &[("slow", 0.05, slow)]);
        // The first is answered for while its function still loads, and the function is called all the same.
        for _ in 0..2 {
            let answered = host.get("slow", "/api/slow");
            assert!(answered.starts_with("HTTP/1.1 504"), "{engine}: {answered}");
        }
        assert!(!host.get("slow", "/api/slow?begun").ends_with("0\r\n\r\n"), "{engine}: cut off");
        host.until("each is told", |host| {
            host.get("slow", "/api/slow?told").contains("told late,late,begun")
        });
    }
}

/// The honest answers beside those: one read to its end is whole, whatever its pieces, and its function is not told
/// anybody left; and work a function hands to `waitUntil` goes on when its visitor does leave.
#[test]
fn an_answer_read_to_its_end_is_whole_and_work_that_must_go_on_does() {
    let honest = "const kept = [];
        const handler = (request, ...given) => {
          const url = new URL(request.url);
          if (url.search === '?kept') return new Response(`kept ${kept}`);
          request.signal.addEventListener('abort', () => url.search !== '?leaves' && kept.push('told'));
          let at = 0;
          const pieces = ['first ', new Uint8Array(0), new Uint8Array(3000000).fill(126), ' last'];
          const body = new ReadableStream({
            async pull(stream) {
              await new Promise((resolve) => setTimeout(resolve, 5));
              const piece = pieces[at++];
              piece === undefined ? stream.close() : stream.enqueue(typeof piece === 'string' ? new TextEncoder().encode(piece) : piece);
            },
          });
          if (url.search !== '?leaves') return new Response(body, { headers: { 'x-own': 'yes' } });
          const [theirs, ours] = body.tee();
          given.at(-1).waitUntil(new Response(ours).text().then((text) => kept.push(text.length)));
          return new Response(theirs);
        };";
    for (place, name, mut host) in everywhere(honest) {
        let whole = answer(host.send(&head("GET", "/api/it", name, "")));
        assert!(whole.contains("x-own: yes") && whole.contains("first "), "{place}: {whole}");
        assert_eq!(whole.matches('~').count(), 3_000_000, "{place}");
        assert!(whole.ends_with("0\r\n\r\n"), "{place}: its end is said");
        let headless = answer(host.send(&head("HEAD", "/api/it", name, "")));
        assert!(headless.contains("x-own: yes") && headless.ends_with("\r\n\r\n"), "{place}: {headless}");
        // Gone as soon as it has asked, as a webhook's sender may be: what it asked for is done.
        leave(&host.send(&head("GET", "/api/it?leaves", name, "")));
        host.until(&format!("{place} keeps it"), |host| {
            host.get(name, "/api/it?kept").contains("kept 3000011")
        });
    }
}
