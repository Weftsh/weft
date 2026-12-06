//! `domains.feature`: custom domains added with the CLI, answered by the router on the server.

use cucumber::then;

use super::builds::through_the_router;
use super::projects::weft;
use crate::world::{TOKEN, Weft};

#[then(regex = r#"^`(weft [^`]+)` shows "([^"]+)"$"#)]
async fn the_command_shows(world: &mut Weft, command: String, text: String) {
    let outcome = weft(world, &command, TOKEN).await;
    assert_eq!(outcome.code, 0, "{outcome:?}");
    assert!(outcome.stdout.contains(&text), "{text:?} is not in: {}", outcome.stdout);
}

/// The command's answer leaves `text` out, in words and as JSON.
#[then(regex = r#"^`(weft [^`]+)` does not show "([^"]+)"$"#)]
async fn the_command_does_not_show(world: &mut Weft, command: String, text: String) {
    let mut commands = vec![command.clone()];
    if !command.contains("--json") {
        commands.push(format!("{command} --json"));
    }
    for command in commands {
        let outcome = weft(world, &command, TOKEN).await;
        assert_eq!(outcome.code, 0, "{outcome:?}");
        assert!(!outcome.stdout.contains(&text), "{text:?} is in `{command}`: {}", outcome.stdout);
    }
}

/// `text` with every run of spaces made one: columns are for people, not for scenarios.
fn words(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[then(expr = "it says to make the record {string}")]
fn it_says_to_make(world: &mut Weft, record: String) {
    let printed = &world.last().stdout;
    assert!(printed.lines().any(|line| words(line) == record), "no line reads {record:?} in: {printed}");
}

#[then(regex = r#"^`(weft domains list [^`]+)` shows the record "([^"]+)" for "([^"]+)"$"#)]
async fn the_list_shows_the_record(world: &mut Weft, command: String, record: String, domain: String) {
    let outcome = weft(world, &command, TOKEN).await;
    assert_eq!(outcome.code, 0, "{outcome:?}");
    let row = format!("{domain} {record}");
    // Where domains are checked (decision 0098), the second column says where each stands.
    let unchecked = |line: &str| {
        let kept: Vec<&str> =
            line.split_whitespace().enumerate().filter(|(i, _)| *i != 1).map(|(_, w)| w).collect();
        kept.join(" ")
    };
    assert!(
        outcome.stdout.lines().any(|line| words(line) == row || unchecked(line) == row),
        "no row reads {row:?} in: {}",
        outcome.stdout
    );
}

#[then(expr = "the router on that server does not answer {string}")]
async fn the_router_does_not_answer(world: &mut Weft, url: String) {
    let (status, body) = through_the_router(world, &url).await;
    assert_eq!(status, 404, "{body}");
}
