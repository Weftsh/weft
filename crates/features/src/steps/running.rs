//! `whats-running.feature`: what each deployment runs, as its build found it (decision 0080).

use cucumber::{given, then};

use crate::world::Weft;

/// An app with a web process, a worker that waits, and a cron, all in its platform.json.
#[given(
    regex = r#"^the repository (\S+) is an app with a worker "(\S+)" and a cron calling "([^"]+)" on "([^"]+)"$"#
)]
fn an_app_with_a_worker_and_a_cron(
    world: &mut Weft,
    repo: String,
    worker: String,
    path: String,
    schedule: String,
) {
    let platform = serde_json::json!({
        "$schema": "https://weft.sh/schema/platform.json",
        "processes": { "web": "python3 server.py", worker.as_str(): format!("python3 {worker}.py") },
        "crons": [{ "path": path, "schedule": schedule }],
    });
    let mut files = crate::steps::apps::app_files("shop");
    files.retain(|(name, _)| name != "Procfile");
    files.push(("platform.json".to_owned(), platform.to_string()));
    files.push((format!("{worker}.py"), "import time\nwhile True:\n    time.sleep(60)\n".to_owned()));
    world.repository = Some((repo, files));
}

/// The first deployment `--json` listed.
fn first_deployment(world: &Weft) -> serde_json::Value {
    let listed: serde_json::Value = serde_json::from_str(&world.last().stdout).expect("not JSON");
    listed.get(0).cloned().expect("no deployment listed")
}

#[then(regex = r#"^its first deployment runs files from "([^"]+)"$"#)]
fn runs_files_from(world: &mut Weft, directory: String) {
    let running = first_deployment(world)["running"].clone();
    assert_eq!(running["site"], serde_json::json!({ "kind": "files", "directory": directory }), "{running}");
}

#[then("its first deployment says nothing of what it runs")]
fn says_nothing_of_what_it_runs(world: &mut Weft) {
    let deployment = first_deployment(world);
    assert_eq!(deployment["status"], "failed", "{deployment}");
    assert!(deployment.get("running").is_none(), "{deployment}");
}
