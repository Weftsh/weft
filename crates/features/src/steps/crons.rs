//! `crons.feature`: a real agent calling crons through a real router, at times the scenario sets on the
//! server's clock. The app is a Node server (started by its `start` script, as framework detection runs
//! one) that writes each request it answers into `calls.txt` beside it.

use std::sync::Arc;
use std::time::Duration;

use cucumber::{given, then, when};
use weft_ports::Clock;

use crate::world::Weft;

/// Appends `<path> <user agent> <authorization>` for each request, then answers 200; `/slow` waits two seconds
/// and is not written down, so a scenario can hold requests open until the server runs more replicas. Every
/// replica of a build writes to the same file.
const SERVER: &str = r#"const fs = require("fs");
require("http")
  .createServer((req, res) => {
    if (req.url.startsWith("/slow")) return setTimeout(() => res.end("ok"), 2000);
    const line = [req.url, req.headers["user-agent"] || "-", req.headers["authorization"] || "-"].join("\t");
    fs.appendFileSync("calls.txt", line + "\n");
    res.end("ok");
  })
  .listen(Number(process.env.PORT), "127.0.0.1");
"#;

#[given(regex = r#"^the repository (\S+) is an app with a cron calling "([^"]+)" on "([^"]+)"$"#)]
fn an_app_with_a_cron(world: &mut Weft, repo: String, path: String, schedule: String) {
    let package = r#"{ "name": "shop", "private": true, "scripts": { "start": "node server.js" } }"#;
    let vercel = serde_json::json!({ "crons": [{ "path": path, "schedule": schedule }] }).to_string();
    let files = vec![
        ("package.json".to_owned(), package.to_owned()),
        ("vercel.json".to_owned(), vercel),
        ("server.js".to_owned(), SERVER.to_owned()),
    ];
    world.repository = Some((repo, files));
}

#[given(regex = r"^it is (\d\d):(\d\d) UTC on the server$")]
#[when(regex = r"^it is (\d\d):(\d\d) UTC on the server$")]
fn it_is(world: &mut Weft, hour: u64, minute: u64) {
    let clock = world.server_clock.as_ref().expect("no server is connected");
    let now = clock.now().as_millis();
    let day = 86_400_000;
    let mut target = now / day * day + (hour * 60 + minute) * 60_000;
    if target < now {
        target += day;
    }
    clock.advance(Duration::from_millis(target - now));
}

#[when("the server runs its crons")]
async fn the_server_runs_its_crons(world: &mut Weft) {
    let agent = Arc::clone(world.agent.as_ref().expect("no server is connected"));
    tokio::task::spawn_blocking(move || {
        for call in agent.run_crons() {
            call.join().unwrap();
        }
        // A turn of the agent's loop sends what the calls wrote to the logs; no job is waiting.
        assert_eq!(agent.run_once().unwrap(), None);
    })
    .await
    .unwrap();
}

/// Every request the production app answered, as `[path, user agent, authorization]`.
pub(super) fn calls(world: &Weft) -> Vec<Vec<String>> {
    let builds = world.agent_data.as_ref().expect("no server is connected").path().join("builds");
    let mut lines = Vec::new();
    for project in std::fs::read_dir(builds).unwrap().flatten() {
        for build in std::fs::read_dir(project.path()).unwrap().flatten() {
            if let Ok(text) = std::fs::read_to_string(build.path().join("calls.txt")) {
                lines.extend(text.lines().map(|l| l.split('\t').map(str::to_owned).collect()));
            }
        }
    }
    lines
}

#[then(expr = "the app was called at {string} as {string} with {string}")]
fn the_app_was_called_with(world: &mut Weft, path: String, agent: String, authorization: String) {
    let calls = calls(world);
    assert!(calls.contains(&vec![path, agent, authorization]), "{calls:?}");
}

#[then(expr = "the app was called at {string} once")]
fn the_app_was_called_once(world: &mut Weft, path: String) {
    let calls = calls(world);
    assert_eq!(calls.iter().filter(|c| c.first() == Some(&path)).count(), 1, "{calls:?}");
}

#[then(expr = "the app was not called at {string}")]
fn the_app_was_not_called(world: &mut Weft, path: String) {
    let calls = calls(world);
    assert!(calls.iter().all(|c| c.first() != Some(&path)), "{calls:?}");
}
