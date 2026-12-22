//! What a visitor's connection does to a web-standard handler's answer (decision 0023), in each place Weft runs one: a
//! function in the function host, a function beside a server on Bun, and a server's own `fetch` in the server host.

use std::io::Read;

use super::running_tests::{Host, answer, engines, head, leave};

/// `handler`, the source of a function called `handler` that takes a `Request`, in each place, and what each is called.
fn everywhere(handler: &str) -> Vec<(String, &'static str, Host)> {
    let function = &format!("{handler}\nexport const GET = handler, HEAD = handler;");
    let app = &format!("{handler}\nexport default {{ fetch: handler }};");
    // Started side by side: starting them is most of what these tests take.
    std::thread::scope(|scope| {
        let mut starting =
            vec![("the server host".to_owned(), "", scope.spawn(|| Host::server("node", app, &[])))];
        for engine in engines() {
            let host = scope.spawn(move || Host::functions(engine, &[("it", 0.0, function)]));
            starting.push((format!("the function host on {engine}"), "it", host));
            let other = "export default { fetch: () => new Response('the app') };";
            let host = scope.spawn(move || Host::on_bun(engine, other, &[("it", 0.0, function)]));
            starting.push((format!("beside Bun.serve on {engine}"), "it", host));
        }
        starting.into_iter().map(|(place, name, host)| (place, name, host.join().unwrap())).collect()
    })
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

/// Work a function finishes at the end of its answer, saving it say, is finished though its visitor has left: the rest
/// is read and thrown away. So it is for one who asked for the head alone.
#[test]
fn an_answer_goes_on_to_its_end_after_its_visitor_has_left() {
    let saves = "const told = [];
        const handler = (request) => {
          if (request.url.endsWith('?told')) return new Response(`told ${told}.`);
          request.signal.addEventListener('abort', () => told.push('aborted'));
          let left = 400;
          return new Response(new ReadableStream({
            // 25 MB, more than waits between the two for a visitor who takes nothing.
            pull(stream) {
              if (left-- > 0) return stream.enqueue(new Uint8Array(65536));
              told.push('saved');
              stream.close();
            },
            cancel() { told.push('cancelled'); },
          }));
        };";
    for (place, name, mut host) in everywhere(saves) {
        begin_and_leave(&host, "/api/it", name);
        host.until(&format!("{place} saves it"), |host| {
            host.get(name, "/api/it?told").contains("told saved.")
        });
        assert!(answer(host.send(&head("HEAD", "/api/it", name, ""))).starts_with("HTTP/1.1 200"), "{place}");
        host.until("the same", |host| host.get(name, "/api/it?told").contains("told saved,saved."));
        assert!(!host.said().contains("function api/it"), "{place}: {}", host.said());
    }
}

/// An event stream, which has no end of its own.
const EVENTS: &str = "const told = [];
    const handler = (request) => {
      if (request.url.endsWith('?told')) return new Response(`told ${told.sort()}`);
      request.signal.addEventListener('abort', () => told.push('aborted'));
      return new Response(new ReadableStream({
        start(stream) { stream.enqueue(new TextEncoder().encode('data: 1\\n\\n')); },
        cancel() { told.push('cancelled'); },
      }));
    };";

/// What never ends is stopped five minutes after its visitor left, and told so in both the ways a web handler can be, so
/// that its timers and the model it calls stop. The five minutes are made short from inside the process.
#[test]
fn an_answer_with_no_end_is_stopped_five_minutes_after_its_visitor_left() {
    let short = "const wait = setTimeout;
        globalThis.setTimeout = (done, ms, ...given) => wait(done, ms === 300000 ? 50 : ms, ...given);";
    for (place, name, mut host) in everywhere(&format!("{short}\n{EVENTS}")) {
        begin_and_leave(&host, "/api/it", name);
        host.until(&format!("{place} tells it"), |host| {
            host.get(name, "/api/it?told").contains("told aborted,cancelled")
        });
        let said = host.said();
        assert!(said.contains("its visitor left, and its answer was stopped 300s later"), "{place}: {said}");
        assert!(!said.contains("failed"), "{place}: {said}");
    }
}

/// A project may say that nothing goes on without its visitor, as Vercel spells it: `supportsCancellation`.
#[test]
fn a_function_whose_project_says_so_is_stopped_as_its_visitor_leaves() {
    for engine in engines() {
        let events = format!("{EVENTS}\nexport const GET = handler;");
        let mut host = Host::cancelling(engine, &[("it", 0.0, &events)]);
        begin_and_leave(&host, "/api/it", "it");
        host.until(engine, |host| host.get("it", "/api/it?told").contains("told aborted,cancelled"));
        assert!(!host.said().contains("function api/it"), "nothing to log: {}", host.said());
    }
}

/// A function past its time limit is stopped, whether its visitor waits (Weft has answered, or cut its answer off) or has
/// left.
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
        let mut host = Host::functions(engine, &[("slow", 0.05, slow), ("left", 0.4, slow)]);
        // The first is answered for while its function still loads, and the function is called all the same.
        for _ in 0..2 {
            let answered = host.get("slow", "/api/slow");
            assert!(answered.starts_with("HTTP/1.1 504"), "{engine}: {answered}");
        }
        // One begun in time is cut off; a busy machine may take longer than that to begin.
        host.until("one has begun in time", |host| {
            let begun = host.get("slow", "/api/slow?begun");
            let in_time = begun.starts_with("HTTP/1.1 200");
            assert!(!in_time || !begun.ends_with("0\r\n\r\n"), "{engine}: it was not cut off: {begun}");
            in_time
        });
        host.until("each is told", |host| {
            host.get("slow", "/api/slow?told").contains("told late,late,begun")
        });
        begin_and_leave(&host, "/api/left?begun", "left");
        host.until("and one left", |host| host.get("left", "/api/left?told").contains("told begun"));
    }
}

/// An answer that fails once it has begun is cut off, so that nothing takes what came of it for the whole: the router
/// kept half a page for every visitor, as it was ended like any other (decision 0148). One that fails before it has
/// begun is answered 500.
#[test]
fn an_answer_that_fails_half_way_is_cut_off_and_never_ended_as_whole() {
    let fails = "const handler = (request) => {
          let left = request.url.endsWith('?begun') ? 1 : 0;
          return new Response(new ReadableStream({
            pull(stream) { left-- > 0 ? stream.enqueue(new TextEncoder().encode('half a page')) : stream.error(new Error('no database')); },
          }));
        };";
    for (place, name, host) in everywhere(fails) {
        let begun = host.get(name, "/api/it?begun");
        assert!(begun.starts_with("HTTP/1.1 200") && begun.contains("half a page"), "{place}: {begun}");
        assert!(
            !begun.contains("0\r\n\r\n") && !begun.contains("failed"),
            "{place} said it was whole: {begun}"
        );
        let none = host.get(name, "/api/it");
        assert!(none.starts_with("HTTP/1.1 500"), "{place}: {none}");
        assert!(host.said().contains("no database"), "{place}: {}", host.said());
    }
}

/// The same of a function that writes its own answer; one it had ended before it failed is its visitor's, whole.
#[test]
fn a_function_that_fails_as_it_writes_cuts_its_answer_off_and_one_it_ended_stands() {
    let writes = "export default (req, res) => {
          res.setHeader('x-own', 'yes');
          if (req.query.at === 'half') res.write('half a page');
          if (req.query.at === 'end') res.end('a whole page');
          if (req.query.at === 'body') return res.write('half a page'), res.end(req.body);
          throw new Error('no database');
        };";
    for engine in engines() {
        let host = Host::functions(engine, &[("writes", 0.0, writes)]);
        let half = host.get("writes", "/api/writes?at=half");
        assert!(!half.contains("0\r\n\r\n") && !half.contains("failed"), "{engine}: {half}");
        assert!(host.get("writes", "/api/writes?at=end").ends_with("a whole page"), "{engine}");
        let none = host.get("writes", "/api/writes");
        assert!(none.starts_with("HTTP/1.1 500") && none.contains("its project's logs say why"), "{none}");
        assert!(!none.contains("x-own"), "{engine}: nothing of the page it did not make: {none}");
        let json = "Content-Type: application/json\r\nContent-Length: 3\r\n";
        let unread = answer(host.send(&(head("POST", "/api/writes?at=body", "writes", json) + "{no")));
        assert!(!unread.contains("0\r\n\r\n"), "{engine}: {unread}");
    }
}

/// The address a function is told it was asked at is its app's, whatever path the visitor sends: it is what the app's
/// links and its check of a form's origin are made from.
#[test]
fn no_path_a_visitor_sends_makes_a_function_think_its_app_is_another_host() {
    let says =
        "const handler = (request) => new Response(`${request.url} ${new URL('/reset', request.url)} said`);";
    for (place, name, host) in everywhere(says) {
        for (path, told) in [
            ("/api/it?next=//evil.test/x", "/api/it?next=//evil.test/x"),
            ("//evil.test/reset", "//evil.test/reset"),
            ("/\\evil.test/reset", "//evil.test/reset"),
            ("//user@evil.test:8080/", "//user@evil.test:8080/"),
            ("//[", "//["),
        ] {
            let said = host.get(name, path);
            let whole = format!("https://shop.example{told} https://shop.example/reset said");
            assert!(said.starts_with("HTTP/1.1 200") && said.contains(&whole), "{place}, {path}: {said}");
        }
        let elsewhere = host.get(name, "https://evil.test/reset");
        assert!(!elsewhere.contains("https://evil.test"), "{place}: {elsewhere}");
    }
    let asks = "export default (req, res) => res.end(`next ${req.query.next}, both ${req.query.a}`);";
    for engine in engines() {
        let host = Host::functions(engine, &[("asks", 0.0, asks)]);
        let said = host.get("asks", "//[?next=/a%20b+c%3F&a=1&a=2");
        assert!(said.ends_with("next /a b c?, both 1,2"), "{engine}: {said}");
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
