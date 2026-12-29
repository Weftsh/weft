//! `jobs.feature`: an app queuing background jobs with its own key, and a real agent delivering them through a
//! real router (decision 0057). The app is a Node server (started by its `start` script) that queues a job when
//! asked at `/queue`, keeps a blob when asked at `/keep` (decision 0058), and writes each POST it is sent into
//! `calls.txt` beside it.

use std::sync::Arc;

use cucumber::{given, then, when};
use serde_json::{Value, json};

use super::builds::{answer, send};
use super::crons::calls;
use super::projects::weft;
use crate::world::{TOKEN, Weft};

/// `GET /queue?path=<hex>&payload=<hex>` queues a job with the app's own key and answers with the control
/// plane's status. `GET /keep?path=<hex>&body=<hex>` asks for an upload URL with the same key and puts the body
/// there, answering with the last status it was given. Every POST is written as `<path> <user agent> <whose key> <content type> <body>`, then answered
/// 200, 401 where the key is not its own (docs/guide.md, "Background jobs"), or 500 at `/api/fail`.
const SERVER: &str = r#"const fs = require("fs");
const unhex = (text) => Buffer.from(text || "", "hex").toString();
require("http")
  .createServer((req, res) => {
    const url = new URL(req.url, "http://app");
    if (req.method === "GET" && url.pathname === "/queue") {
      const job = { path: unhex(url.searchParams.get("path")), payload: unhex(url.searchParams.get("payload")) };
      return fetch(`${process.env.WEFT_API_URL}/v1/projects/${process.env.WEFT_PROJECT}/jobs`, {
        method: "POST",
        headers: { authorization: `Bearer ${process.env.WEFT_TOKEN}`, "content-type": "application/json" },
        body: JSON.stringify(job),
      }).then(
        async (answer) => { res.statusCode = answer.status; res.end(await answer.text()); },
        (error) => { res.statusCode = 502; res.end(String(error)); },
      );
    }
    if (req.method === "GET" && url.pathname === "/keep") {
      const blobs = `${process.env.WEFT_API_URL}/v1/projects/${process.env.WEFT_PROJECT}/blobs`;
      const headers = { authorization: `Bearer ${process.env.WEFT_TOKEN}`, "content-type": "application/json" };
      const asked = { path: unhex(url.searchParams.get("path")) };
      return fetch(blobs, { method: "POST", headers, body: JSON.stringify(asked) })
        .then(async (answer) => {
          if (!answer.ok) return answer;
          const signed = await answer.json();
          return fetch(signed.url, { method: "PUT", body: unhex(url.searchParams.get("body")) });
        })
        .then(
          async (answer) => { res.statusCode = answer.status; res.end(await answer.text()); },
          (error) => { res.statusCode = 502; res.end(String(error)); },
        );
    }
    if (req.method !== "POST") return res.end("ok");
    let body = "";
    req.on("data", (chunk) => (body += chunk));
    req.on("end", () => {
      const whose = req.headers.authorization === `Bearer ${process.env.WEFT_TOKEN}` ? "own key" : "another key";
      const line = [url.pathname, req.headers["user-agent"] || "-", whose, req.headers["content-type"] || "-", body];
      fs.appendFileSync("calls.txt", line.join("\t") + "\n");
      res.statusCode = url.pathname === "/api/fail" ? 500 : whose === "own key" ? 200 : 401;
      res.end("ok");
    });
  })
  .listen(Number(process.env.PORT), "127.0.0.1");
"#;

fn hex(text: &str) -> String {
    text.bytes().map(|byte| format!("{byte:02x}")).collect()
}

#[given(regex = r"^the repository (\S+) is an app that queues jobs$")]
fn an_app_that_queues_jobs(world: &mut Weft, repo: String) {
    let package = r#"{ "name": "shop", "private": true, "scripts": { "start": "node server.js" } }"#;
    let files =
        vec![("package.json".to_owned(), package.to_owned()), ("server.js".to_owned(), SERVER.to_owned())];
    world.repository = Some((repo, files));
}

#[when(regex = r#"^the app queues a job for "([^"]+)" with (\S+)$"#)]
async fn the_app_queues_a_job(world: &mut Weft, path: String, payload: String) {
    let url = format!("shop.weft.test/queue?path={}&payload={}", hex(&path), hex(&payload));
    let (status, _, body) = answer(world, &url, &[]).await;
    assert_eq!(status, 200, "the control plane answered the app: {body}");
}

#[when("the server delivers its jobs")]
async fn the_server_delivers_its_jobs(world: &mut Weft) {
    let agent = Arc::clone(world.agent.as_ref().expect("no server is connected"));
    tokio::task::spawn_blocking(move || {
        for delivery in agent.deliver_jobs(None).unwrap() {
            delivery.join().unwrap();
        }
    })
    .await
    .unwrap();
}

#[then(regex = r#"^the app was sent (\S+) at "([^"]+)" as "([^"]+)" with its own key$"#)]
fn the_app_was_sent(world: &mut Weft, payload: String, path: String, agent: String) {
    let calls = calls(world);
    let expected = vec![path, agent, "own key".to_owned(), "application/json".to_owned(), payload];
    assert!(calls.contains(&expected), "{calls:?}");
}

/// Sent as a delivery is, by someone who holds a preview's key.
#[then("the app refuses a job sent with the previews' key")]
async fn refuses_a_job_with_the_previews_key(world: &mut Weft) {
    let bearer = format!("Bearer {}", key_of(world, "preview"));
    let headers = [("authorization", bearer.as_str())];
    let (status, _, _) = send(world, "POST", "shop.weft.test/api/forged", &headers, "{}").await;
    assert_eq!(status, 401, "{:?}", calls(world));
}

#[then(regex = r#"^the app was sent a job at "([^"]+)" (\d+) times?$"#)]
async fn the_app_was_sent_times(world: &mut Weft, path: String, times: usize) {
    let calls = calls(world);
    let sent = calls.iter().filter(|call| call.first() == Some(&path)).count();
    if sent != times {
        // What each delivery came to (answered, or why no answer came), so a failure says where it stopped.
        let jobs = weft(world, "weft jobs list shop", TOKEN).await;
        panic!("the app was sent {sent} at {path}, not {times}: {calls:?}\n{}{}", jobs.stdout, jobs.stderr);
    }
}

/// The keys the builds of `environment` (production or preview) were given, oldest first, from the variables the
/// agent keeps for each of its builds.
fn keys_of(world: &Weft, environment: &str) -> Vec<String> {
    let builds = world.agent_data.as_ref().expect("no server is connected").path().join("builds");
    let written = format!(".shop.{environment}.");
    let mut keys = Vec::new();
    for project in std::fs::read_dir(builds).unwrap().flatten() {
        for file in std::fs::read_dir(project.path()).unwrap().flatten() {
            if !file.file_name().to_string_lossy().ends_with(".env.json") {
                continue;
            }
            let Ok(text) = std::fs::read_to_string(file.path()) else { continue };
            let env: Value = serde_json::from_str(&text).unwrap();
            if let Some(key) = env["WEFT_TOKEN"].as_str().filter(|key| key.contains(&written)) {
                keys.push((file.metadata().and_then(|meta| meta.modified()).unwrap(), key.to_owned()));
            }
        }
    }
    keys.sort();
    keys.into_iter().map(|(_, key)| key).collect()
}

/// The key the newest build of `environment` was given: the one its app holds.
pub(super) fn key_of(world: &Weft, environment: &str) -> String {
    let keys = keys_of(world, environment);
    keys.last().cloned().unwrap_or_else(|| panic!("no build of shop's {environment} was given a key"))
}

/// What an app's key is asked to do: its method, path and body.
fn asked(action: &str) -> (&'static str, String, Option<Value>) {
    match action {
        "deploys shop" => ("POST", "/v1/projects/shop/deployments".to_owned(), Some(json!({}))),
        "reads shop's production variables" => {
            ("GET", "/v1/projects/shop/env/values/production".to_owned(), None)
        }
        "rotates shop's key" => ("POST", "/v1/projects/shop/app-key/rotate".to_owned(), Some(json!({}))),
        keep if keep.starts_with("keeps a blob for ") => {
            let project = keep.trim_start_matches("keeps a blob for ");
            ("POST", format!("/v1/projects/{project}/blobs"), Some(json!({"path": "notes/hello.txt"})))
        }
        queue => {
            let project = queue.strip_prefix("queues a job for ").expect("an action the step knows");
            ("POST", format!("/v1/projects/{project}/jobs"), Some(json!({"path": "/api/email"})))
        }
    }
}

/// Asks the control plane with `key`, as the app would: the status it answered, and what it said.
async fn ask_with(world: &Weft, key: String, action: &str) -> (u16, String) {
    let (method, path, body) = asked(action);
    let url = format!("{}{path}", world.api.clone().expect("the control plane is not running"));
    tokio::task::spawn_blocking(move || {
        let agent: ureq::Agent = ureq::Agent::config_builder().http_status_as_error(false).build().into();
        let bearer = format!("Bearer {key}");
        let response = match body {
            Some(body) if method == "POST" => {
                agent.post(&url).header("authorization", &bearer).send_json(body)
            }
            _ => agent.get(&url).header("authorization", &bearer).call(),
        };
        let mut response = response.unwrap();
        (response.status().as_u16(), response.body_mut().read_to_string().unwrap_or_default())
    })
    .await
    .unwrap()
}

#[then(regex = r"^the app's (production|preview) key is refused with status (\d+) when it (.+)$")]
async fn the_key_is_refused(world: &mut Weft, environment: String, status: u16, action: String) {
    let key = key_of(world, &environment);
    let (got, said) = ask_with(world, key, &action).await;
    assert_eq!(got, status, "{said}");
}

#[then(regex = r"^the app's production key with (\S+) written in for shop is refused with status (\d+)$")]
async fn a_forged_key_is_refused(world: &mut Weft, project: String, status: u16) {
    let forged = key_of(world, "production").replacen(".shop.", &format!(".{project}."), 1);
    let (got, said) = ask_with(world, forged, &format!("queues a job for {project}")).await;
    assert_eq!(got, status, "{said}");
}

#[then(regex = r"^the key production's first build was given is refused with status (\d+) when it (.+)$")]
async fn the_first_key_is_refused(world: &mut Weft, status: u16, action: String) {
    let keys = keys_of(world, "production");
    let first = keys.first().cloned().expect("no build of shop's production was given a key");
    let (got, said) = ask_with(world, first, &action).await;
    assert_eq!(got, status, "{said}");
}
