//! `env.feature`: variables set, listed, pulled and given to apps, through the real CLI and control plane.

use cucumber::{given, then};
use weft_ports::EnvStore;

use super::projects::weft;
use crate::world::{TOKEN, Weft};

#[then(regex = r#"^`(weft env [^`]+)` shows "([^"]+)" for "([^"]+)"$"#)]
async fn the_listing_shows(world: &mut Weft, command: String, name: String, environments: String) {
    let outcome = weft(world, &command, TOKEN).await;
    let line = outcome.stdout.lines().find(|line| line.split_whitespace().next() == Some(name.as_str()));
    let line = line.unwrap_or_else(|| panic!("{name} is not listed: {}", outcome.stdout));
    assert!(line.ends_with(&environments), "{line:?} is not for {environments}");
}

#[then(regex = r#"^`(weft env [^`]+)` does not show "([^"]+)"$"#)]
async fn the_listing_hides(world: &mut Weft, command: String, text: String) {
    let outcome = weft(world, &command, TOKEN).await;
    assert_eq!(outcome.code, 0, "{outcome:?}");
    assert!(!outcome.stdout.contains(&text), "{text} is shown: {}", outcome.stdout);
    let json = weft(world, &format!("{command} --json"), TOKEN).await;
    assert!(!json.stdout.contains(&text), "{text} is in the JSON: {}", json.stdout);
}

#[then(regex = r#"^`(weft env pull [^`]+)` prints "([^"]+)"$"#)]
async fn pull_prints(world: &mut Weft, command: String, line: String) {
    let outcome = weft(world, &command, TOKEN).await;
    assert!(outcome.stdout.lines().any(|l| l == line), "no line {line:?} in: {}", outcome.stdout);
}

#[then(regex = r#"^the command fails with exit code (\d+) saying "([^"]+)"$"#)]
fn fails_saying(world: &mut Weft, code: i32, text: String) {
    let last = world.last();
    assert_eq!(last.code, code, "{last:?}");
    assert!(last.stderr.contains(&text), "stderr lacks {text:?}: {}", last.stderr);
}

/// Reads the control plane's own store: what an attacker with a copy of the database would see.
#[then(regex = r#"^the stored value of (\S+) is not "([^"]+)"$"#)]
async fn the_stored_value_is_sealed(world: &mut Weft, name: String, value: String) {
    let state = world.control_plane.as_ref().expect("the control plane is not running");
    let project = state.projects().get(&weft_domain::TeamId::first(), "shop").await.unwrap();
    let stored = state.env.list(&project.id).await.unwrap();
    let mine: Vec<_> = stored.iter().filter(|s| s.name.as_str() == name).collect();
    assert!(!mine.is_empty(), "{name} is not stored");
    for stored in mine {
        assert!(!String::from_utf8_lossy(&stored.sealed).contains(&value), "{name} is stored in the clear");
    }
}

#[given(regex = r"^the repository (\S+) is an app that answers with its (\S+) variable$")]
fn an_app_answering_with_a_variable(world: &mut Weft, repo: String, variable: String) {
    let greeting = format!("\" + os.environ.get(\"{variable}\", \"(unset)\") + \"");
    world.repository = Some((repo, super::apps::app_files(&greeting)));
}
