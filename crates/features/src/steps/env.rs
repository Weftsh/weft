//! `env.feature`: variables set, listed, pulled and copied, through the real CLI and control plane.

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

#[then(regex = r#"^`(weft env pull [^`]+)` prints "([^"]+)"$"#)]
async fn pull_prints(world: &mut Weft, command: String, line: String) {
    let line = super::hosts::scoped_text(world, &line).await;
    let outcome = weft(world, &command, TOKEN).await;
    assert_eq!(outcome.code, 0, "{outcome:?}");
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

/// A server made for Vercel, a `server.js` with no framework (decision 0133), that answers with two of its variables, and
/// a build that writes what it saw of them to `public/build.txt`, which is served before the server; with `vercel.json`
/// beside them, as the step's docstring says it.
#[given(
    regex = r"^the repository (\S+) is a Node server that answers with its (\S+) and (\S+) variables, with this vercel\.json:$"
)]
fn a_node_server_with_a_vercel_json(
    world: &mut Weft,
    step: &cucumber::gherkin::Step,
    repo: String,
    first: String,
    second: String,
) {
    let config = step.docstring.clone().expect("the step needs the file as a docstring");
    let read = |name: &str| format!("(process.env.{name} ?? \"(unset)\")");
    let (first, second) = (read(&first), read(&second));
    let server = format!(
        "require(\"node:http\").createServer((req, res) => res.end({first} + \" \" + {second} + \" at \" + req.url))\n  \
         .listen(process.env.PORT);\n"
    );
    let build = format!(
        "const fs = require(\"node:fs\");\nfs.mkdirSync(\"public\", {{ recursive: true }});\n\
         fs.writeFileSync(\"public/build.txt\", {first} + \" \" + {second});\n"
    );
    let package = r#"{ "name": "shop", "private": true, "scripts": { "build": "node build.js" } }"#;
    let files = vec![
        ("package.json".to_owned(), package.to_owned()),
        ("server.js".to_owned(), server),
        ("build.js".to_owned(), build),
        ("vercel.json".to_owned(), config),
        // `public` is served before the server when the checkout has it (decision 0133).
        ("public/robots.txt".to_owned(), "User-agent: *".to_owned()),
    ];
    world.repository = Some((repo, files));
}

#[given(regex = r#"^its newest commit is by "([^"]+)", saying "([^"]+)"$"#)]
fn the_newest_commit_says(world: &mut Weft, author: String, message: String) {
    super::builds::repository(world).note_newest(&message, &author);
}
