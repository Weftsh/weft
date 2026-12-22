//! `domains.feature`: custom domains added with the CLI, answered by the router on the server.

use cucumber::{given, then};
use weft_domain::{CustomDomain, TeamId};
use weft_ports::DomainStore;

use super::builds::through_the_router;
use super::projects::weft;
use crate::world::{TOKEN, Weft};

/// Written to the store: each is one `weft domains add`, and the scenario is about the one after them.
#[given(regex = r"^(\S+) has (\d+) custom domains$")]
async fn has_custom_domains(world: &mut Weft, project: String, count: usize) {
    let state = world.control_plane.as_ref().expect("the control plane is not running");
    let project = state.projects().get(&TeamId::first(), &project).await.unwrap().id;
    for n in 0..count {
        let domain = CustomDomain::parse(&format!("d{n}.shop.example"), &[]).unwrap();
        state.custom_domains.add(&project, &domain).await.unwrap();
    }
}

#[then(regex = r#"^`(weft [^`]+)` shows "([^"]+)"$"#)]
async fn the_command_shows(world: &mut Weft, command: String, text: String) {
    let text = super::hosts::scoped_text(world, &text).await;
    let outcome = weft(world, &command, TOKEN).await;
    assert_eq!(outcome.code, 0, "{outcome:?}");
    assert!(outcome.stdout.contains(&text), "{text:?} is not in: {}", outcome.stdout);
}

/// The command's answer leaves `text` out, in words and as JSON.
#[then(regex = r#"^`(weft [^`]+)` does not show "([^"]+)"$"#)]
async fn the_command_does_not_show(world: &mut Weft, command: String, text: String) {
    let text = super::hosts::scoped_text(world, &text).await;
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
async fn it_says_to_make(world: &mut Weft, record: String) {
    let record = scoped_record(world, &record).await;
    let printed = &world.last().stdout;
    assert!(printed.lines().any(|line| words(line) == record), "no line reads {record:?} in: {printed}");
}

#[then(regex = r#"^`(weft domains list [^`]+)` shows the record "([^"]+)" for "([^"]+)"$"#)]
async fn the_list_shows_the_record(world: &mut Weft, command: String, record: String, domain: String) {
    let record = scoped_record(world, &record).await;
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

/// Rewrites a free Weft host in a DNS record line (`CNAME www shop.weft.test`) to its scoped form.
async fn scoped_record(world: &Weft, record: &str) -> String {
    let mut parts: Vec<String> = record.split_whitespace().map(str::to_owned).collect();
    if let Some(last) = parts.last_mut() {
        *last = super::hosts::scoped_host(world, last).await;
    }
    parts.join(" ")
}

#[then(expr = "the router on that server does not answer {string}")]
async fn the_router_does_not_answer(world: &mut Weft, url: String) {
    let (status, body) = through_the_router(world, &url).await;
    assert_eq!(status, 404, "{body}");
}
