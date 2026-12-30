//! The hosts as they run, asked as the router asks them, by a visitor who sends whatever they like: each test writes
//! them beside a build as the agent does, starts one with the server's own `node` (and `bun`, where there is one: CI's
//! runners have none, decision 0136), and speaks HTTP to it byte by byte.

use std::io::{Read, Write};
use std::net::{Shutdown, TcpStream};
use std::os::unix::process::CommandExt;
use std::process::{Child, Command, Stdio};
use std::time::Duration;

use weft_domain::{ApiFunction, ApiFunctions, BuildOutput, ConfigKind, DeploySpec, Service, ServiceKind};
use weft_testkit::time_that_ran::Limit;
use weft_testkit::{TempDir, free_port, write_program};

use super::write;
use crate::listener::{Owner, owner};

/// A host serving a build, stopped when dropped.
pub(super) struct Host {
    child: Child,
    port: u16,
    work: TempDir,
}

/// The programs to run a host with: `node`, and `bun` where the machine has it.
pub(super) fn engines() -> impl Iterator<Item = &'static str> {
    let there = |program: &&str| {
        let asked =
            Command::new(program).arg("--version").stdout(Stdio::null()).stderr(Stdio::null()).status();
        *program == "node" || asked.is_ok_and(|status| status.success())
    };
    ["node", "bun"].into_iter().filter(there)
}

impl Host {
    /// The function host, on `engine`, over these functions in `api/`: each a name, the seconds it may run (0 for as
    /// long as it likes) and its source.
    pub(super) fn functions(engine: &str, functions: &[(&str, f64, &str)]) -> Self {
        Self::over(engine, functions, manifest(functions))
    }

    /// The same, over functions their project says to stop as soon as their visitor leaves (`supportsCancellation`).
    pub(super) fn cancelling(engine: &str, functions: &[(&str, f64, &str)]) -> Self {
        let api = manifest(functions);
        let cancels = api.functions.iter().map(|function| function.name.clone()).collect();
        Self::over(engine, functions, ApiFunctions { cancels, ..api })
    }

    /// The same, over functions their project says take requests of at most `most` bytes (`maxBodySize`).
    pub(super) fn taking(engine: &str, most: u64, functions: &[(&str, f64, &str)]) -> Self {
        let api = manifest(functions);
        let body_limits = api.functions.iter().map(|function| (function.name.clone(), most)).collect();
        Self::over(engine, functions, ApiFunctions { body_limits, ..api })
    }

    fn over(engine: &str, functions: &[(&str, f64, &str)], api: ApiFunctions) -> Self {
        let command = format!("WEFT_API=.weft/api-functions.json exec {engine} .weft/function-host.mjs");
        Self::start(&DeploySpec { api: Some(api), ..serving(&command) }, functions, &[])
    }

    /// The server host on Bun: `bun` itself, or, for `node`, a Node that has what the hosts use of Bun (`STAND_IN`), so
    /// that what they do on Bun is tried where there is none.
    pub(super) fn on_bun(engine: &str, app: &str, functions: &[(&str, f64, &str)]) -> Self {
        Self::server(bun(engine), app, functions)
    }

    /// The server host, by the command `run`, over the app `app` exports, with these functions in `api/` beside it.
    pub(super) fn server(run: &str, app: &str, functions: &[(&str, f64, &str)]) -> Self {
        let api_in_server = Some(manifest(functions)).filter(|api| !api.functions.is_empty());
        let command = format!("exec {run} .weft/server-host.mjs app.mjs");
        let files = [("app.mjs", app), ("bun.mjs", STAND_IN)];
        Self::start(&DeploySpec { api_in_server, ..serving(&command) }, functions, &files)
    }

    /// The function host on Node over a build output's functions, each a name, its source, and whether it is given to Bun:
    /// the machine's own `bun`, or, for `node`, a `bun` that is Node by another name, as the host starts what it finds.
    pub(super) fn output(bun: &str, functions: &[(&str, &str, bool)]) -> Self {
        let output = BuildOutput {
            functions: functions.iter().map(|(name, ..)| format!("api/{name}")).collect(),
            ..BuildOutput::default()
        };
        let mut files = Vec::new();
        for (name, source, on_bun) in functions {
            let runtime = if *on_bun { "bun1.x" } else { "nodejs22.x" };
            let config = format!(r#"{{"runtime":"{runtime}","handler":"index.mjs"}}"#);
            let dir = format!(".vercel/output/functions/api/{name}.func");
            files.push((format!("{dir}/.vc-config.json"), config));
            files.push((format!("{dir}/index.mjs"), (*source).to_owned()));
        }
        files.push(("bin/bun".to_owned(), "#!/bin/sh\nexec node \"$@\"\n".to_owned()));
        let files: Vec<_> = files.iter().map(|(path, text)| (path.as_str(), text.as_str())).collect();
        let named = if bun == "node" { "PATH=$PWD/bin:$PATH " } else { "" };
        let command = format!("{named}exec node .weft/function-host.mjs");
        Self::start(&DeploySpec { output: Some(output), ..serving(&command) }, &[], &files)
    }

    /// The server host by the command `run`, over `app`, started on `port` whoever holds it, and not waited for.
    pub(super) fn server_at(port: u16, run: &str, app: &str) -> Self {
        let command = format!("exec {run} .weft/server-host.mjs app.mjs");
        Self::begin(&serving(&command), &[], &[("app.mjs", app), ("bun.mjs", STAND_IN)], port)
    }

    fn start(spec: &DeploySpec, functions: &[(&str, f64, &str)], files: &[(&str, &str)]) -> Self {
        let mut host = Self::begin(spec, functions, files, free_port());
        host.until("it serves", |host| {
            // Its port was let go for it to take, and another test's host may have taken it first.
            if host.ended().is_some() && host.said().contains("EADDRINUSE") {
                host.port = free_port();
                host.child = run(&spec.services[0].command, &host.work, host.port);
            }
            host.serves()
        });
        host
    }

    /// The host, begun on `port` and not waited for.
    fn begin(spec: &DeploySpec, functions: &[(&str, f64, &str)], files: &[(&str, &str)], port: u16) -> Self {
        let work = TempDir::new("weft-hosts-running");
        std::fs::create_dir_all(work.path().join("api")).unwrap();
        for (name, _, source) in functions {
            std::fs::write(work.path().join(format!("api/{name}.mjs")), source).unwrap();
        }
        for (path, text) in files {
            let path = work.path().join(path);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            if text.starts_with("#!") {
                write_program(&path, text);
            } else {
                std::fs::write(path, text).unwrap();
            }
        }
        write(spec, work.path()).unwrap();
        // Parts of a second, which a deploy cannot ask for, so that no test waits one out.
        let limits: Vec<String> =
            functions.iter().map(|(name, seconds, _)| format!("\"api/{name}\":{seconds}")).collect();
        std::fs::write(work.path().join(".weft/function-limits.json"), format!("{{{}}}", limits.join(",")))
            .unwrap();
        Self { child: run(&spec.services[0].command, &work, port), port, work }
    }

    /// Whether the host listens on its port.
    pub(super) fn serves(&self) -> bool {
        owner(self.port, Some(&[self.child.id()])) == Owner::Ours
    }

    /// Waits until `holds`, and says whether the host still runs, and what it said, when it never does.
    pub(super) fn until(&mut self, what: &str, mut holds: impl FnMut(&mut Self) -> bool) {
        let limit = Limit::of(Duration::from_secs(20));
        while !holds(self) {
            if limit.is_over() {
                let ended = self.child.try_wait().unwrap();
                let state =
                    ended.map_or_else(|| "still runs".to_owned(), |status| format!("ended, {status}"));
                panic!("never happened: {what}; the host on port {} {state}\n{}", self.port, self.said());
            }
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// What the host has written to its log.
    pub(super) fn said(&self) -> String {
        std::fs::read_to_string(self.work.path().join("said")).unwrap()
    }

    /// Whether the host's process has ended, and with what status.
    pub(super) fn ended(&mut self) -> Option<i32> {
        self.child.try_wait().unwrap().and_then(|status| status.code())
    }

    /// A connection with `bytes` sent on it.
    pub(super) fn send(&self, bytes: &str) -> TcpStream {
        let connected = TcpStream::connect(("127.0.0.1", self.port));
        let mut visitor = connected.unwrap_or_else(|error| panic!("{error}: {}", self.said()));
        visitor.set_read_timeout(Some(Duration::from_secs(20))).unwrap();
        visitor.write_all(bytes.as_bytes()).unwrap();
        visitor
    }

    /// The whole answer to `GET <target>` handed to the function `name`, or to the app when it is empty.
    pub(super) fn get(&self, name: &str, target: &str) -> String {
        answer(self.send(&head("GET", target, name, "")))
    }
}

impl Drop for Host {
    fn drop(&mut self) {
        // The group, as the host may have started a Bun beside it.
        let group = format!("-{}", self.child.id());
        let _gone = Command::new("kill").args(["-KILL", "--", &group]).stderr(Stdio::null()).status();
        let _reaped = self.child.wait();
    }
}

/// The command for Bun: `bun` itself, or, for `node`, a Node that has what the hosts use of Bun (`STAND_IN`).
pub(super) fn bun(engine: &str) -> &str {
    if engine == "node" { "node --import ./bun.mjs" } else { engine }
}

/// `command` started in `work`, to serve on `port`.
fn run(command: &str, work: &TempDir, port: u16) -> Child {
    Command::new("sh")
        .args(["-c", command])
        .current_dir(work.path())
        .env("PORT", port.to_string())
        .process_group(0)
        .stderr(std::fs::File::create(work.path().join("said")).unwrap())
        .spawn()
        .unwrap()
}

/// A request's head, as the router sends it for `https://shop.example<target>`, with `more` headers, each on a line.
pub(super) fn head(method: &str, target: &str, function: &str, more: &str) -> String {
    let named =
        if function.is_empty() { String::new() } else { format!("x-weft-function: api/{function}\r\n") };
    format!(
        "{method} {target} HTTP/1.1\r\nHost: shop.example\r\nX-Forwarded-Host: shop.example\r\n\
         X-Forwarded-Proto: https\r\nConnection: close\r\n{named}{more}\r\n"
    )
}

/// Everything the host answers on this connection, until it closes it.
pub(super) fn answer(mut visitor: TcpStream) -> String {
    let mut bytes = Vec::new();
    // A connection the host cuts off is what some tests look for: what came first is the answer.
    let _cut_off = visitor.read_to_end(&mut bytes);
    String::from_utf8_lossy(&bytes).into_owned()
}

/// `Bun.serve` on Node: a `fetch` given each request with its body as a stream, which fails when the visitor leaves, and
/// its answer sent as the visitor takes it.
const STAND_IN: &str = "import http from 'node:http';
import { pipeline, Readable } from 'node:stream';
const serve = ({ port, hostname, fetch }) => {
  const server = http.createServer(async (req, res) => {
    const body = ['GET', 'HEAD'].includes(req.method) ? undefined : Readable.toWeb(req);
    const gone = new AbortController();
    res.on('close', () => gone.abort());
    const init = { method: req.method, headers: req.headers, body, duplex: 'half', signal: gone.signal };
    const answer = await fetch(new Request(`http://${req.headers.host}${req.url}`, init), server);
    if (res.destroyed) return void answer.body?.cancel();
    res.writeHead(answer.status, Object.fromEntries(answer.headers));
    if (answer.body) pipeline(Readable.fromWeb(answer.body), res, () => undefined);
    else res.end();
  });
  return server.listen(port, hostname);
};
globalThis.Bun = { serve };
";

/// Closes a visitor's connection with what they sent half way.
pub(super) fn leave(visitor: &TcpStream) {
    visitor.shutdown(Shutdown::Both).unwrap();
}

fn serving(command: &str) -> DeploySpec {
    let mut spec = DeploySpec::empty(ConfigKind::Detected);
    let service = Service { name: "web".to_owned(), command: command.to_owned(), kind: ServiceKind::Web };
    spec.services.push(service);
    spec
}

fn manifest(functions: &[(&str, f64, &str)]) -> ApiFunctions {
    let function = |name: &str| ApiFunction { name: format!("api/{name}"), file: format!("api/{name}.mjs") };
    ApiFunctions {
        functions: functions.iter().map(|(name, ..)| function(name)).collect(),
        extensions: vec!["mjs".to_owned()],
        ..ApiFunctions::default()
    }
}

const OK: (&str, f64, &str) = ("ok", 0.0, "export const GET = () => new Response('well');");

/// Decision 0067: what a function goes on doing past its limit goes nowhere, and every other carries on. It answered
/// in a callback, where a header set on an answer already sent throws with nobody to catch it, and that ended the host.
#[test]
fn a_function_that_answers_in_a_callback_after_its_limit_leaves_the_others_running() {
    let late = "let went = 'no';
        export default (req, res) => {
          if (req.query.went) return res.json({ went });
          setTimeout(() => {
            res.status(200).setHeader('x-late', '1').json({ late: true });
            res.writeHead(200).write('more', () => { went = 'on'; });
            res.redirect('/elsewhere');
          }, 60);
        };";
    for engine in engines() {
        let mut host = Host::functions(engine, &[("late", 0.03, late), OK]);
        let answered = host.get("late", "/api/late");
        assert!(answered.starts_with("HTTP/1.1 504"), "{answered}");
        assert!(answered.contains("ran past its 0.03s time limit"), "{answered}");
        host.until("the callback ran to its end", |host| {
            host.get("late", "/?went=1").contains(r#""went":"on""#)
        });
        assert!(host.get("ok", "/api/ok").contains("well"), "{engine}: {}", host.said());
    }
}

/// A promise a function does not wait for may fail: its own answer stands, and so does the host.
#[test]
fn a_promise_a_function_does_not_wait_for_fails_alone() {
    let stray = "export default (req, res) => {
          if (req.query.answer === 'late') return void setTimeout(() => res.end('answered'), 20);
          Promise.reject(new Error('the webhook is down'));
          res.end('answered');
        };";
    for engine in engines() {
        let mut host = Host::functions(engine, &[("stray", 0.0, stray), OK]);
        assert!(host.get("stray", "/api/stray").contains("answered"));
        host.until("the log says so", |host| host.said().contains("the webhook is down"));
        assert!(host.get("stray", "/api/stray?answer=late").contains("answered"));
        assert!(host.get("ok", "/api/ok").contains("well"), "{engine}: {}", host.said());
        assert_eq!(host.ended(), None);
    }
}

/// The promise was what would have answered: the visitor is told the function failed rather than left waiting, as they
/// were told by the host's end before.
#[test]
fn a_visitor_is_not_left_waiting_on_a_promise_that_failed() {
    let query = "export default (req, res) => {
          const rows = new Promise((_, fail) => setTimeout(() => fail(new Error('no database')), 5));
          rows.then((all) => res.json(all));
        };";
    let host = Host::functions("node", &[("query", 0.0, query), OK]);
    let answered = host.get("query", "/api/query");
    assert!(answered.starts_with("HTTP/1.1 500"), "{answered}{}", host.said());
    assert!(
        host.said().contains("function api/query: a promise it did not wait for failed: Error: no database")
    );
    assert!(host.get("ok", "/api/ok").contains("well"), "{}", host.said());
}

/// After an exception nobody caught, going on is unsafe: the host ends, for the agent to start again, but not before
/// the visitors of its other functions have their answers.
#[test]
fn an_exception_nobody_caught_ends_the_host_once_the_others_have_answered() {
    let slow = "let go; const gone = new Promise((resolve) => { go = resolve; });
        export const GET = () => new Response(new ReadableStream({
          async start(stream) { stream.enqueue('first '); globalThis.go = go; await gone; stream.enqueue('last'); stream.close(); },
        }));";
    let throws = "export default (req, res) => {
          setTimeout(() => { setTimeout(globalThis.go, 30); throw new Error('nobody caught this'); }, 1);
        };";
    for engine in engines() {
        let mut host = Host::functions(engine, &[("slow", 0.0, slow), ("throws", 0.0, throws)]);
        let mut waiting = host.send(&head("GET", "/api/slow", "slow", ""));
        let mut begun = [0];
        waiting.read_exact(&mut begun).unwrap();
        let failed = host.get("throws", "/api/throws");
        assert!(failed.starts_with("HTTP/1.1 500"), "{engine}: {failed}{}", host.said());
        assert!(answer(waiting).contains("last"), "{engine}: {}", host.said());
        host.until("the host ends", |host| host.ended().is_some());
        assert_eq!(host.ended(), Some(1));
        assert!(host.said().contains("nobody caught this"));
    }
}

/// A project that listens for these itself, as an error reporter's SDK does, decides what follows, as before.
#[test]
fn a_function_that_listens_for_what_nobody_caught_keeps_the_process_its_own() {
    let listens = "process.on('uncaughtException', () => undefined);
        process.on('unhandledRejection', () => undefined);
        export default (req, res) => {
          setTimeout(() => { throw new Error('mine'); }, 1);
          Promise.reject(new Error('mine too'));
          setTimeout(() => res.end('answered'), 20);
        };";
    let mut host = Host::functions("node", &[("listens", 0.0, listens), OK]);
    assert!(host.get("listens", "/api/listens").contains("answered"), "{}", host.said());
    assert!(host.get("ok", "/api/ok").contains("well"));
    assert_eq!(host.ended(), None);
}
