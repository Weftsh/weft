//! What the bodies of requests to functions may hold of the one process that runs them all (decision 0233), for a
//! function that takes a `Request`, one that takes Node's own, and one with Vercel's helpers.

use std::io::Write;
use std::net::{Shutdown, TcpStream};
use std::time::Duration;

use super::running_tests::{Host, answer, engines, head, leave};

const MB: usize = 1024 * 1024;

/// Of 64 MB, a quarter is 16: 14 for one body, or for all of the large ones, and 2 only small ones may fill. `here` is what
/// has come of the bodies of requests not over yet.
const SMALL: (&str, f64, &str) = (
    "small",
    0.0,
    "import http from 'node:http';
    import os from 'node:os';
    os.totalmem = () => 67108864;
    export let here = 0;
    const { push } = http.IncomingMessage.prototype;
    http.IncomingMessage.prototype.push = function (piece, ...more) {
      if (this.came === undefined) this.on('close', () => (here -= this.came));
      this.came = (this.came ?? 0) + (piece?.length ?? 0);
      here += piece?.length ?? 0;
      return push.call(this, piece, ...more);
    };",
);

/// Two that read their body whole, and, where it is `?waits`, go on once `?go` is asked for.
const WHOLE: [(&str, f64, &str); 2] = [
    (
        "web",
        0.0,
        "import { here } from './small.mjs';
        let [told, held, go] = [0, 0, []];
        export const GET = (request) => {
          if (request.url.endsWith('?go')) go.splice(0).forEach((on) => on());
          return new Response(`held ${held}, told ${told}, here ${here}.`);
        };
        export const POST = async (request) => {
          try {
            const { byteLength } = await request.arrayBuffer();
            if (request.url.endsWith('?waits')) await new Promise((resolve) => { held = go.push(resolve); });
            return new Response(`read ${byteLength}.`);
          } catch {
            told += 1;
            return new Response('half of it');
          }
        };",
    ),
    (
        "node",
        0.0,
        "import { here } from './small.mjs';
        let [told, held, go] = [0, 0, []];
        export default async (req, res) => {
          if (req.url.endsWith('?go')) go.splice(0).forEach((on) => on());
          if (req.method === 'GET') return res.end(`held ${held}, told ${told}, here ${here}.`);
          const all = [];
          req.on('data', (piece) => all.push(piece));
          req.on('aborted', () => (told += 1));
          await new Promise((resolve) => req.on('end', resolve));
          if (req.url.endsWith('?waits')) await new Promise((resolve) => { held = go.push(resolve); });
          res.end(`read ${Buffer.concat(all).length}.`);
        };",
    ),
];

/// One that takes its body as a stream.
const ON: (&str, f64, &str) = (
    "on",
    0.0,
    "export const POST = async (request) => {
      let read = 0;
      for await (const piece of request.body) read += piece.length;
      return new Response(`read ${read}.`);
    };",
);

/// A host of both, and what else is given, in the memory `SMALL` says.
fn small(engine: &str, more: &[(&'static str, f64, &'static str)]) -> Host {
    let host = Host::functions(engine, &[WHOLE.as_slice(), &[SMALL], more].concat());
    assert!(host.get("web", "/").contains("held 0"));
    host
}

/// The answer to `size` bytes posted to the function `name`: their length said, or, when it is not, in chunks.
fn post(host: &Host, name: &str, query: &str, size: usize, said: bool) -> String {
    answer(begin(host, name, query, size, size, said))
}

/// The same, once the first `sent` of them are on their way, before the answer is read.
fn begin(host: &Host, name: &str, query: &str, size: usize, sent: usize, said: bool) -> TcpStream {
    let length =
        if said { format!("Content-Length: {size}") } else { "Transfer-Encoding: chunked".to_owned() };
    // Vercel's helpers read a body that says what it is.
    let kind = if name == "helped" { "Content-Type: text/plain\r\n" } else { "" };
    let more = format!("{kind}{length}\r\n");
    let visitor = host.send(&head("POST", &format!("/api/{name}{query}"), name, &more));
    let mut sending = visitor.try_clone().unwrap();
    std::thread::spawn(move || {
        let piece = vec![b'a'; MB / 4];
        for at in (0..sent).step_by(piece.len()) {
            let piece = &piece[..piece.len().min(sent - at)];
            let chunk = if said { Vec::new() } else { format!("{:x}\r\n", piece.len()).into_bytes() };
            let end: &[u8] = if said { b"" } else { b"\r\n" };
            // One that is refused may be closed before it has sent all it has.
            if sending.write_all(&[&chunk, piece, end].concat()).is_err() {
                return;
            }
        }
        let _closed = if said { Ok(()) } else { sending.write_all(b"0\r\n\r\n") };
    });
    visitor
}

/// A visitor who sends more than there is room for is refused, whatever length they say, where it was the memory of
/// every function of the project. The function is told, as it is of one who leaves half way, and the others go on.
#[test]
fn a_body_there_could_never_be_room_for_is_refused_and_its_function_told() {
    for engine in engines() {
        let mut host = small(engine, &[]);
        for (name, ..) in WHOLE {
            for (said, told) in [(true, "told 1,"), (false, "told 2,")] {
                let refused = post(&host, name, "", 20 * MB, said);
                assert!(refused.starts_with("HTTP/1.1 413"), "{engine}, {name}: {refused}{}", host.said());
                assert!(refused.contains("more than the 14 MB its function takes"), "{refused}");
                host.until("it is told", |host| host.get(name, "/").contains(told));
            }
            let whole = post(&host, name, "", 13 * MB, false);
            assert!(
                whole.contains(&format!("read {}.", 13 * MB)),
                "{engine}, {name}: {whole}{}",
                host.said()
            );
        }
        assert!(host.said().contains("function api/web: refused a request that carries more than 14 MB"));
    }
}

/// Large ones take turns, and small ones never wait for them: nobody's uploads close the app to everyone.
#[test]
fn a_body_waits_its_turn_while_others_hold_the_room_and_a_small_one_does_not() {
    for engine in engines() {
        let mut host = small(engine, &[]);
        for (name, ..) in WHOLE {
            let many: Vec<_> = (0..15).map(|_| begin(&host, name, "?waits", MB, MB, true)).collect();
            host.until("they are held", |host| host.get(name, "/").contains("held 15"));
            let more = post(&host, name, "", 2 * MB, true);
            assert!(
                more.starts_with("HTTP/1.1 503"),
                "{engine}, {name}: with the others past a quarter: {more}"
            );
            host.get(name, "/?go");
            for one in many {
                assert!(answer(one).contains(&format!("read {MB}.")), "{engine}, {name}");
            }

            let first = begin(&host, name, "?waits", 13 * MB, 13 * MB, true);
            host.until("the first is held", |host| host.get(name, "/").contains("held 1,"));
            let second = post(&host, name, "", 10 * MB, true);
            assert!(second.starts_with("HTTP/1.1 503"), "{engine}, {name}: {second}");
            assert!(second.to_lowercase().contains("retry-after: 5"), "{second}");
            let small = post(&host, name, "", MB, true);
            assert!(small.contains(&format!("read {MB}.")), "{engine}, {name}: {small}");

            host.get(name, "/?go");
            assert!(
                answer(first).contains(&format!("read {}.", 13 * MB)),
                "{engine}, {name}: {}",
                host.said()
            );
            // One who leaves half way gives back the room theirs had, too.
            let half = begin(&host, name, "", 14 * MB, 9 * MB, true);
            host.until("half of it is there", |host| {
                host.get(name, "/").contains(&format!("here {}.", 9 * MB))
            });
            assert!(post(&host, name, "", 10 * MB, true).starts_with("HTTP/1.1 503"), "{engine}, {name}");
            leave(&half);
            host.until("it is gone", |host| host.get(name, "/").contains("here 0."));
            let again = post(&host, name, "", 13 * MB, true);
            assert!(again.contains(&format!("read {}.", 13 * MB)), "{engine}, {name}: {again}");
        }
    }
}

/// One visitor who sends all but the end of many bodies, and waits, closes the app to nobody: theirs give way, one by
/// one, to those that need the room, where a body that has come whole is its function's for as long as it takes. Time
/// goes fifty times as fast for the host.
#[test]
fn a_body_whose_end_never_comes_gives_way_to_those_that_need_the_room() {
    let hurried = "const now = performance.now.bind(performance);
        performance.now = () => now() * 50;
        export const GET = () => new Response('here');";
    for engine in engines() {
        let mut host = small(engine, &[("hurried", 0.0, hurried)]);
        assert!(host.get("hurried", "/").contains("here"));
        for (name, ..) in WHOLE {
            // One after another: those that came first give way first, and three may stay.
            let stalled: Vec<_> = (1..=16)
                .map(|nth| {
                    let visitor = begin(&host, name, "", MB, MB - 1, true);
                    let here = format!("here {}.", nth * (MB - 1));
                    host.until("it holds its part of the room", |host| host.get(name, "/").contains(&here));
                    visitor
                })
                .collect();
            std::thread::sleep(Duration::from_millis(300));
            let small = post(&host, name, "", 1_000, true);
            assert!(small.contains("read 1000."), "{engine}, {name}: {small}{}", host.said());
            let large = post(&host, name, "", 13 * MB, true);
            assert!(large.contains(&format!("read {}.", 13 * MB)), "{engine}, {name}: {large}");
            let mut stalled = stalled.into_iter();
            assert!(answer(stalled.next().unwrap()).starts_with("HTTP/1.1 408"), "{engine}, {name}");
            stalled.for_each(|visitor| drop(visitor.shutdown(Shutdown::Both)));
            host.until("they are gone", |host| host.get(name, "/").contains("here 0."));

            let whole = begin(&host, name, "?waits", 13 * MB, 13 * MB, true);
            host.until("it has come whole", |host| host.get(name, "/").contains("held 1,"));
            let mut late = begin(&host, name, "", 2_000, 1_000, true);
            std::thread::sleep(Duration::from_millis(300));
            let refused = post(&host, name, "", 2 * MB, true);
            assert!(refused.starts_with("HTTP/1.1 503"), "{engine}, {name}: {refused}");
            // Its room would not have been enough, so it is not made to give it up.
            late.write_all(&[b'a'; 1_000]).unwrap();
            let late = answer(late);
            assert!(late.contains("read 2000."), "{engine}, {name}: {late}");
            host.get(name, "/?go");
            assert!(answer(whole).contains(&format!("read {}.", 13 * MB)), "{engine}, {name}");
        }
    }
}

/// One that answers first and reads what it was sent afterwards, as a webhook's may, holds it only until it has it all.
#[test]
fn a_body_its_function_reads_after_it_has_answered_gives_its_room_back() {
    let early = "let whole = 0;
        export default (req, res) => {
          if (req.method === 'GET') return res.end(`whole ${whole}.`);
          const all = [];
          req.on('data', (piece) => all.push(piece)).on('end', () => (whole += 1));
          res.end('taken');
        };";
    for engine in engines() {
        let mut host = small(engine, &[("early", 0.0, early)]);
        let head = head("POST", "/api/early", "early", &format!("Content-Length: {}\r\n", 9 * MB));
        // As the router asks, whose connection outlives the answer.
        let head = head.replace("Connection: close\r\n", "");
        let mut all = host.send(&head);
        all.write_all(&vec![b'a'; 9 * MB]).unwrap();
        host.until("it has it all", |host| host.get("early", "/").contains("whole 1."));
        // Another leaves half way, answered already.
        let mut half = host.send(&head);
        half.write_all(&vec![b'a'; 8 * MB]).unwrap();
        host.until("half of it is there", |host| host.get("web", "/").contains(&format!("here {}.", 8 * MB)));
        leave(&half);
        host.until("there is room again", |host| {
            post(host, "web", "", 10 * MB, true).contains(&format!("read {}.", 10 * MB))
        });
        let whole = post(&host, "web", "", 13 * MB, true);
        assert!(whole.contains(&format!("read {}.", 13 * MB)), "{engine}: {whole}{}", host.said());
    }
}

/// A function that passes its body on as it comes, to a bucket say, has the host hold none of it: any size goes through.
#[test]
fn a_body_its_function_takes_as_a_stream_may_be_of_any_size() {
    let piped = "import { Writable } from 'node:stream';
        import { pipeline } from 'node:stream/promises';
        export default async (req, res) => {
          let read = 0;
          const to = () => new Writable({ write(piece, _, next) { read += piece.length; setImmediate(next); } });
          if (req.url.endsWith('?pipeline')) await pipeline(req, to());
          else await new Promise((resolve) => req.pipe(to()).on('finish', resolve));
          res.end(`read ${read}.`);
        };";
    for engine in engines() {
        let host = small(engine, &[ON, ("piped", 0.0, piped)]);
        for (name, query) in [("on", ""), ("piped", ""), ("piped", "?pipeline")] {
            let whole = post(&host, name, query, 40 * MB, true);
            assert!(whole.contains(&format!("read {}.", 40 * MB)), "{engine}, {name}{query}: {whole}");
        }
    }
}

/// A project says another number for one body, more or less, and Vercel's helpers, which stop at Vercel's 4.5 MB, take it.
#[test]
fn a_function_takes_as_much_as_its_project_says() {
    let helped = "export default (req, res) => res.send(`read ${req.body.length}.`);";
    let functions = [WHOLE[0], WHOLE[1], SMALL, ON, ("helped", 0.0, helped)];
    for engine in engines() {
        let more = Host::taking(engine, 18 * MB as u64, &functions);
        let less = Host::taking(engine, 5000, &functions);
        assert!(more.get("web", "/").contains("held 0"));
        for (name, ..) in WHOLE {
            let large = post(&more, name, "", 17 * MB, true);
            assert!(large.contains(&format!("read {}.", 17 * MB)), "{engine}, {name}: {large}");
            assert!(post(&more, name, "", 19 * MB, true).starts_with("HTTP/1.1 413"), "{engine}, {name}");
            assert!(post(&less, name, "", 5000, true).contains("read 5000."), "{engine}, {name}");
            assert!(post(&less, name, "", 5001, false).starts_with("HTTP/1.1 413"), "{engine}, {name}");
        }
        assert!(post(&less, "on", "", 5000, true).contains("read 5000."), "{engine}: as a stream");
        assert!(post(&less, "on", "", 5001, false).starts_with("HTTP/1.1 413"), "{engine}: as a stream");
        assert!(post(&more, "helped", "", 5 * MB, true).contains(&format!("read {}.", 5 * MB)), "{engine}");
        let none = small(engine, &[("helped", 0.0, helped)]);
        assert!(
            post(&none, "helped", "", 5 * MB, true).starts_with("HTTP/1.1 413"),
            "{engine}: Vercel's, as before"
        );
    }
}

/// The Bun beside a host on Node counts what its own functions are sent, as every byte of it goes on to them.
#[test]
fn a_function_given_to_bun_beside_node_is_held_to_what_its_own_process_has_room_for() {
    let whole = "import os from 'node:os';
        os.totalmem = () => 67108864;
        export default { fetch: async (request) => new Response(`read ${(await request.arrayBuffer()).byteLength}.`) };";
    for bun in engines() {
        let host = Host::output(bun, &[("whole", whole, true)]);
        assert!(host.get("whole", "/").contains("read 0."), "{bun}: {}", host.said());
        // Refused as they send: more than one, as an answer lost with its connection is lost now and then.
        for _ in 0..4 {
            let refused = post(&host, "whole", "", 20 * MB, true);
            assert!(refused.starts_with("HTTP/1.1 413"), "{bun}: {refused}{}", host.said());
        }
        let taken = post(&host, "whole", "", 13 * MB, true);
        assert!(taken.contains(&format!("read {}.", 13 * MB)), "{bun}: {taken}{}", host.said());
    }
}

/// What a function that never returns had of a visitor who has left is not counted for ever: five minutes, made short
/// from inside the process.
#[test]
fn a_body_whose_function_never_returns_gives_its_room_back_in_the_end() {
    let stuck = "const wait = setTimeout;
        globalThis.setTimeout = (done, ms, ...given) => wait(done, ms === 300000 ? 300 : ms, ...given);
        let has = 0;
        export const GET = () => new Response(`has ${has}.`);
        export const POST = async (request) => {
          has = (await request.arrayBuffer()).byteLength;
          return new Promise(() => {});
        };";
    for engine in engines() {
        let mut host = small(engine, &[("stuck", 0.0, stuck)]);
        let left = begin(&host, "stuck", "", 13 * MB, 13 * MB, true);
        host.until("it has it all", |host| host.get("stuck", "/").contains(&format!("has {}.", 13 * MB)));
        leave(&left);
        let refused = post(&host, "web", "", 10 * MB, true);
        assert!(refused.starts_with("HTTP/1.1 503"), "{engine}: it is held yet: {refused}");
        host.until("there is room again", |host| {
            post(host, "web", "", 10 * MB, true).contains(&format!("read {}.", 10 * MB))
        });
    }
}
