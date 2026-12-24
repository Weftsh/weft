//! `local-dev.feature`: `weft link` and `weft dev` in a real git checkout on this machine, run as a shell in
//! that folder would run them (its `PWD`).

use std::path::Path;
use std::process::Command;

use cucumber::{given, when};
use weft_testkit::TempDir;

use super::projects::weft_with;
use crate::world::{Outcome, TOKEN, Weft};

fn git(dir: &Path, args: &[&str]) {
    let ran = Command::new("git").arg("-C").arg(dir).args(args).output().unwrap();
    assert!(ran.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&ran.stderr));
}

#[given(regex = r#"^a checkout of (\S+) on branch "([^"]+)" whose dev command prints PORT and API_URL$"#)]
fn a_checkout(world: &mut Weft, repo: String, branch: String) {
    let dir = TempDir::new("checkout");
    git(dir.path(), &["init", "--quiet", "--initial-branch", &branch]);
    git(dir.path(), &["remote", "add", "origin", &format!("https://github.com/{repo}.git")]);
    let config = r#"{ "devCommand": "echo PORT=$PORT; echo API_URL=$API_URL" }"#;
    std::fs::write(dir.path().join("vercel.json"), config).unwrap();
    world.checkout = Some(dir);
}

async fn run_in(world: &Weft, command: &str, folder: &Path) -> Outcome {
    let pwd = folder.to_string_lossy().into_owned();
    weft_with(world, command, TOKEN, &[("PWD", &pwd)]).await
}

#[when(regex = r"^I run `(.+)` in the checkout$")]
async fn i_run_in_the_checkout(world: &mut Weft, command: String) {
    let folder = world.checkout.as_ref().expect("no checkout").path().to_owned();
    world.last = Some(run_in(world, &command, &folder).await);
}

#[given(regex = r"^I ran `(.+)` in the checkout$")]
async fn i_ran_in_the_checkout(world: &mut Weft, command: String) {
    let folder = world.checkout.as_ref().expect("no checkout").path().to_owned();
    let outcome = run_in(world, &command, &folder).await;
    assert_eq!(outcome.code, 0, "`{command}` failed: {}", outcome.stderr);
}

#[when(regex = r"^I run `(.+)` in an empty folder$")]
async fn i_run_in_an_empty_folder(world: &mut Weft, command: String) {
    let empty = TempDir::new("empty");
    world.last = Some(run_in(world, &command, empty.path()).await);
}

#[when(regex = r#"^I run `(.+)` in the checkout's folder "([^"]+)", reached through a link$"#)]
async fn i_run_in_a_folder_through_a_link(world: &mut Weft, command: String, folder: String) {
    let checkout = world.checkout.as_ref().expect("no checkout").path().to_owned();
    std::fs::create_dir_all(checkout.join(&folder)).unwrap();
    let beside = TempDir::new("linked-checkout");
    let link = beside.path().join("shop");
    std::os::unix::fs::symlink(&checkout, &link).unwrap();
    world.last = Some(run_in(world, &command, &link.join(folder)).await);
}

#[given(regex = r#"^the checkout's "([^"]+)" is a link to its folder "([^"]+)"$"#)]
fn a_link_in_the_checkout(world: &mut Weft, link: String, folder: String) {
    let checkout = world.checkout.as_ref().expect("no checkout").path();
    std::fs::create_dir_all(checkout.join(&folder)).unwrap();
    std::os::unix::fs::symlink(folder, checkout.join(link)).unwrap();
}

#[when(regex = r#"^I run `(.+)` in the checkout's folder "([^"]+)"$"#)]
async fn i_run_in_a_folder(world: &mut Weft, command: String, folder: String) {
    let checkout = world.checkout.as_ref().expect("no checkout").path().to_owned();
    world.last = Some(run_in(world, &command, &checkout.join(folder)).await);
}
