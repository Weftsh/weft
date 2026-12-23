//! `app-sdk.feature`: an app built on `@weftsh/app` (decision 0105), with the package's own files beside it as an
//! install would put them, run by a real agent behind a real router: it keeps files in the team's bucket and
//! queues jobs with its own key, and checks each POST it is sent with `jobs.isFromWeft`.

use cucumber::{given, then, when};

use super::builds::{answer, send};
use super::crons::calls;
use crate::world::Weft;

/// The package's files, from `web/app-sdk/src`, where the app imports them from.
const SDK: [(&str, &str); 5] = [
    ("index.mjs", include_str!("../../../../web/app-sdk/src/index.mjs")),
    ("client.mjs", include_str!("../../../../web/app-sdk/src/client.mjs")),
    ("blobs.mjs", include_str!("../../../../web/app-sdk/src/blobs.mjs")),
    ("jobs.mjs", include_str!("../../../../web/app-sdk/src/jobs.mjs")),
    ("routes.mjs", include_str!("../../../../web/app-sdk/src/routes.mjs")),
];

/// `GET /keep`, `/read`, `/list`, `/remove` and `/queue` do what their names say with the SDK, each input in hex,
/// and answer what came of it, or `502` with the `WeftError`'s status, code and words. Every POST is checked with
/// `jobs.isFromWeft`, written to `calls.txt` as `<path> <by Weft or refused> <body>`, and answered 200 or 401.
const SERVER: &str = r#"import { appendFileSync } from "node:fs";
import { createServer } from "node:http";
import { blobs, jobs } from "./vendor/weft-app/index.mjs";

const asked = {
  "/keep": async (q) => { await blobs.put(q("path"), q("body"), { contentType: "text/plain" }); return "kept"; },
  "/read": async (q) => (await (await blobs.get(q("path")))?.text()) ?? "no such file",
  "/list": async (q) => (await blobs.list({ prefix: q("prefix") })).blobs.map((b) => `${b.path} ${b.size}`).join(", "),
  "/remove": async (q) => { await blobs.delete(q("path")); return "removed"; },
  "/queue": async (q) => (await jobs.enqueue(q("path"), JSON.parse(q("payload")))).state,
};

createServer((req, res) => {
  const url = new URL(req.url, "http://app");
  const handle = asked[url.pathname];
  if (req.method === "GET" && handle) {
    const q = (name) => Buffer.from(url.searchParams.get(name) ?? "", "hex").toString();
    return handle(q).then(
      (text) => res.end(text),
      (error) => { res.statusCode = 502; res.end(`${error.name} ${error.status} ${error.code}: ${error.message}`); },
    );
  }
  if (req.method !== "POST") return res.end("ok");
  let body = "";
  req.on("data", (chunk) => (body += chunk));
  req.on("end", () => {
    const byWeft = jobs.isFromWeft(req);
    appendFileSync("calls.txt", [url.pathname, byWeft ? "by Weft" : "refused", body].join("\t") + "\n");
    res.statusCode = byWeft ? 200 : 401;
    res.end(byWeft ? "done" : "not Weft's");
  });
}).listen(Number(process.env.PORT), "127.0.0.1");
"#;

fn hex(text: &str) -> String {
    text.bytes().map(|byte| format!("{byte:02x}")).collect()
}

/// What the app answered when asked to do `what` with `inputs`.
async fn ask(world: &Weft, what: &str, inputs: &[(&str, &str)]) -> (u16, String) {
    let query: Vec<String> = inputs.iter().map(|(name, value)| format!("{name}={}", hex(value))).collect();
    let (status, _, body) = answer(world, &format!("shop.weft.test/{what}?{}", query.join("&")), &[]).await;
    (status, body)
}

#[given(regex = r"^the repository (\S+) is an app built on Weft's SDK$")]
fn an_app_built_on_the_sdk(world: &mut Weft, repo: String) {
    let package = r#"{ "name": "shop", "private": true, "scripts": { "start": "node server.mjs" } }"#;
    let mut files =
        vec![("package.json".to_owned(), package.to_owned()), ("server.mjs".to_owned(), SERVER.to_owned())];
    files.extend(SDK.iter().map(|(name, text)| (format!("vendor/weft-app/{name}"), (*text).to_owned())));
    world.repository = Some((repo, files));
}

#[given(regex = r#"^the app kept "([^"]*)" at "([^"]+)" with the SDK$"#)]
#[when(regex = r#"^the app keeps "([^"]*)" at "([^"]+)" with the SDK$"#)]
async fn the_app_keeps(world: &mut Weft, text: String, path: String) {
    assert_eq!(ask(world, "keep", &[("path", &path), ("body", &text)]).await, (200, "kept".to_owned()));
}

#[when(regex = r#"^the app keeps "([^"]*)" at "([^"]+)" with the SDK, it is refused with "([^"]+)"$"#)]
async fn the_app_is_refused(world: &mut Weft, text: String, path: String, words: String) {
    let (status, said) = ask(world, "keep", &[("path", &path), ("body", &text)]).await;
    assert_eq!(status, 502, "{said}");
    assert!(said.starts_with("WeftError ") && said.contains(&words), "{said}");
}

#[then(regex = r#"^the app reads "([^"]*)" from "([^"]+)" with the SDK$"#)]
async fn the_app_reads(world: &mut Weft, text: String, path: String) {
    assert_eq!(ask(world, "read", &[("path", &path)]).await, (200, text));
}

#[then(regex = r#"^the app finds no file at "([^"]+)" with the SDK$"#)]
async fn the_app_finds_nothing(world: &mut Weft, path: String) {
    assert_eq!(ask(world, "read", &[("path", &path)]).await, (200, "no such file".to_owned()));
}

#[then(regex = r#"^the app lists "([^"]*)" under "([^"]*)" with the SDK$"#)]
async fn the_app_lists(world: &mut Weft, listed: String, prefix: String) {
    assert_eq!(ask(world, "list", &[("prefix", &prefix)]).await, (200, listed));
}

#[when(regex = r#"^the app removes "([^"]+)" with the SDK$"#)]
async fn the_app_removes(world: &mut Weft, path: String) {
    assert_eq!(ask(world, "remove", &[("path", &path)]).await, (200, "removed".to_owned()));
}

#[when(regex = r#"^the app queues a job for "([^"]+)" with (\S+) with the SDK$"#)]
async fn the_app_queues(world: &mut Weft, path: String, payload: String) {
    assert_eq!(
        ask(world, "queue", &[("path", &path), ("payload", &payload)]).await,
        (200, "waiting".to_owned())
    );
}

#[then(regex = r#"^the app was sent (\S+) at "([^"]+)" by Weft$"#)]
fn the_app_was_sent(world: &mut Weft, payload: String, path: String) {
    let calls = calls(world);
    assert!(calls.contains(&vec![path, "by Weft".to_owned(), payload]), "{calls:?}");
}

#[then(regex = r#"^a POST of (\S+) to the app at "([^"]+)" with another key is refused with status (\d+)$"#)]
async fn a_forged_post_is_refused(world: &mut Weft, payload: String, path: String, status: u16) {
    let forged = [("authorization", "Bearer wak1.someone.else"), ("content-type", "application/json")];
    let (answered, _, said) = send(world, "POST", &format!("shop.weft.test{path}"), &forged, &payload).await;
    assert_eq!((answered, said.as_str()), (status, "not Weft's"));
    assert!(calls(world).contains(&vec![path, "refused".to_owned(), payload]));
}
