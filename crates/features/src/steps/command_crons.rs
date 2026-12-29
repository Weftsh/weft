//! `command-crons.feature`: crons that run a command (decision 0095), run by a real agent at times the scenario sets
//! on the server's clock, their output read back with `weft logs`.

use cucumber::{given, then};

use super::apps::{app_answering, app_files};
use super::projects::weft;
use crate::world::{TOKEN, Weft};

/// A Python app answering "hello", with its web process and one cron running `command` in its platform.json.
#[given(regex = r#"^the repository (\S+) is an app with a cron running "([^"]+)" on "([^"]+)"$"#)]
fn an_app_with_a_command_cron(world: &mut Weft, repo: String, command: String, schedule: String) {
    let platform = serde_json::json!({
        "$schema": "https://weft.sh/schema/platform.json",
        "processes": { "web": "python3 server.py" },
        "crons": [{ "command": command, "schedule": schedule }],
    });
    let files = vec![
        ("platform.json".to_owned(), platform.to_string()),
        ("server.py".to_owned(), app_answering("hello")),
    ];
    world.repository = Some((repo, files));
}

#[given(regex = r#"^the repository (\S+) is an app that answers "([^"]+)" with the Procfile line "(.+)"$"#)]
fn an_app_with_a_procfile_line(world: &mut Weft, repo: String, greeting: String, line: String) {
    let mut files = app_files(&greeting);
    files.retain(|(name, _)| name != "Procfile");
    files.push(("Procfile".to_owned(), format!("web: python3 server.py\n{line}\n")));
    world.repository = Some((repo, files));
}

/// The lines `command` prints whose process (`<time> <process> <revision> <text>`) is `process`.
pub(super) async fn lines_from(world: &mut Weft, command: &str, process: &str) -> Vec<String> {
    let outcome = weft(world, command, TOKEN).await;
    assert_eq!(outcome.code, 0, "{outcome:?}");
    outcome
        .stdout
        .lines()
        .filter(|line| line.split_whitespace().nth(1) == Some(process))
        .map(str::to_owned)
        .collect()
}

#[then(regex = r#"^`(weft logs [^`]+)` shows nothing from "([^"]+)"$"#)]
async fn the_logs_show_nothing_from(world: &mut Weft, command: String, process: String) {
    let lines = lines_from(world, &command, &process).await;
    assert!(lines.is_empty(), "{lines:#?}");
}

#[then(regex = r#"^`(weft logs [^`]+)` shows "([^"]+)" from "([^"]+)" once$"#)]
async fn the_logs_show_once(world: &mut Weft, command: String, text: String, process: String) {
    let lines = lines_from(world, &command, &process).await;
    let found: Vec<&String> = lines.iter().filter(|line| line.contains(&text)).collect();
    assert_eq!(found.len(), 1, "{lines:#?}");
}
