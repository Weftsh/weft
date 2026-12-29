//! `project-stop.feature`: an app of a web process, a worker, a cron and background jobs, run as real processes, stopped and
//! started again (decision 1829).

use std::sync::Arc;

use cucumber::{given, then, when};
use tokio::time::Instant;

use super::command_crons::lines_from;
use super::https::ANSWERED_WITHIN;
use super::jobs::key_of;
use super::projects::weft;
use crate::world::{TOKEN, Weft};

/// Answers a GET with its GREETING, and writes the path of each request that Weft makes to it into `calls.txt`.
const SERVER: &str = r#"const fs = require("fs");
require("http")
  .createServer((req, res) => {
    if (/^(vercel-cron|weft-jobs)/.test(req.headers["user-agent"] || "")) fs.appendFileSync("calls.txt", req.url + "\n");
    res.end(process.env.GREETING);
  })
  .listen(Number(process.env.PORT), "127.0.0.1");
"#;

/// Says its GREETING once, as it starts.
const WORKER: &str = r#"console.log("working for " + process.env.GREETING);
setInterval(() => {}, 1000);
"#;

#[given(
    regex = r#"^the repository (\S+) is an app with a worker, and a cron calling "([^"]+)" on "([^"]+)"$"#
)]
fn an_app_with_a_worker_and_a_cron(world: &mut Weft, repo: String, path: String, schedule: String) {
    let platform = serde_json::json!({
        "processes": { "web": "node server.js", "worker": "node worker.js" },
        "crons": [{ "path": path, "schedule": schedule }],
    });
    let files = [
        ("package.json", r#"{ "name": "shop", "private": true }"#),
        ("platform.json", &platform.to_string()),
        ("server.js", SERVER),
        ("worker.js", WORKER),
    ];
    world.repository = Some((repo, files.map(|(name, text)| (name.to_owned(), text.to_owned())).into()));
}

/// The server takes turns, as time passing would have it do, until the control plane says that nothing of shop runs.
#[given("the server has ended shop")]
#[when("the server has ended shop")]
#[then("the server has ended shop")]
async fn the_server_has_ended_shop(world: &mut Weft) {
    let since = Instant::now();
    loop {
        let shop = weft(world, "weft projects get shop", TOKEN).await;
        if shop.stdout.contains("and nothing of it runs") {
            return;
        }
        assert!(since.elapsed() < ANSWERED_WITHIN, "{}{}", shop.stdout, shop.stderr);
        takes_a_turn(world).await;
    }
}

async fn takes_a_turn(world: &Weft) {
    let agent = Arc::clone(world.agent.as_ref().expect("no server is connected"));
    tokio::task::spawn_blocking(move || agent.run_once()).await.unwrap().unwrap();
}

#[then(regex = r#"^shop's worker has said "([^"]+)" (once|twice)$"#)]
async fn the_worker_has_said(world: &mut Weft, text: String, times: String) {
    let expected = if times == "once" { 1 } else { 2 };
    let since = Instant::now();
    loop {
        let lines = lines_from(world, "weft logs shop", "worker").await;
        let said = lines.iter().filter(|line| line.contains(&text)).count();
        if said == expected {
            return;
        }
        // Its line is sent with a turn after it was written.
        assert!(said < expected && since.elapsed() < ANSWERED_WITHIN, "{lines:#?}");
        takes_a_turn(world).await;
    }
}

#[when(regex = r"^the app runs `(.+)` with its own key$")]
async fn the_app_runs(world: &mut Weft, command: String) {
    let key = key_of(world, "production");
    world.last = Some(weft(world, &command, &key).await);
}
