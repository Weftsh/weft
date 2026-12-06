//! `abuse-controls.feature`: a hosted control plane's account age and daily allowances (decision 0088), through the
//! real control plane, CLI and sign-in, with the fake GitHub saying when each account was made.

use std::time::Duration;

use cucumber::{given, then, when};
use weft_domain::Timestamp;

use super::projects::start_control_plane;
use super::sign_in::github_id;
use crate::browser::{AtGitHub, Browser};
use crate::world::Weft;

const DAY: Duration = Duration::from_secs(24 * 3600);

#[given(regex = r"^the control plane is open to sign-up for GitHub accounts at least (\d+) days old$")]
async fn open_to_accounts_this_old(world: &mut Weft, days: u32) {
    world.abuse.min_account_days = Some(days);
    start_control_plane(world, true, true).await;
}

/// Started again with the allowance, as it was otherwise: before anything else happens in the scenario.
#[given(regex = r"^the control plane allows (\d+) (project|server)s? a day for each team$")]
async fn allows_this_many_a_day(world: &mut Weft, count: u32, kind: String) {
    match kind.as_str() {
        "project" => world.abuse.per_day.projects = Some(count),
        _ => world.abuse.per_day.servers = Some(count),
    }
    let open = world.control_plane.as_ref().is_some_and(|state| state.open_sign_up);
    start_control_plane(world, world.github.is_some(), open).await;
}

/// GitHub says so from their next sign-in on. The clock starts a moment after the epoch, so it first moves on past
/// that day.
#[given(regex = r"^(\S+)'s GitHub account was made (\d+) days? ago$")]
fn account_made_days_ago(world: &mut Weft, login: String, days: u32) {
    let clock = world.clock.as_ref().expect("the control plane is not running");
    let ago = DAY * days;
    if Duration::from_millis(weft_ports::Clock::now(&**clock).as_millis()) <= ago {
        clock.advance(ago + DAY);
    }
    let now = weft_ports::Clock::now(&**clock).as_millis();
    let made = Timestamp::from_millis(now - u64::try_from(ago.as_millis()).unwrap());
    world.github.as_ref().expect("the control plane has no GitHub sign-in").made_at(&login, made);
}

#[when(regex = r"^(\d+) hours? pass(?:es)?$")]
fn hours_pass(world: &mut Weft, hours: u64) {
    world
        .clock
        .as_ref()
        .expect("the control plane is not running")
        .advance(Duration::from_secs(hours * 3600));
}

#[when(regex = r"^(\S+) signs in with GitHub in a browser$")]
async fn signs_in_with_github(world: &mut Weft, login: String) {
    let api = world.api.clone().expect("the control plane is not running");
    let github =
        std::sync::Arc::clone(world.github.as_ref().expect("the control plane has no GitHub sign-in"));
    let (browser, page) = tokio::task::spawn_blocking(move || {
        let person = AtGitHub { github: &github, id: github_id(&login), login: &login, orgs: &[] };
        let mut browser = Browser::new();
        let page = browser.visit(&format!("{api}/v1/auth/github"), Some(&person));
        (browser, page)
    })
    .await
    .unwrap();
    world.browser = Some(browser);
    world.page = Some(page);
}

/// What the dashboard asks first, with the browser's session: who is this (`auth.whoami`).
#[then(regex = r#"^the dashboard's sign-in check is refused with (\d+), saying "([^"]+)"$"#)]
async fn sign_in_check_refused(world: &mut Weft, status: u16, text: String) {
    let url = format!("{}/v1/me", world.api.clone().expect("the control plane is not running"));
    let mut browser = world.browser.take().expect("nobody signed in with a browser");
    let (browser, page) = tokio::task::spawn_blocking(move || {
        let page = browser.visit(&url, None);
        (browser, page)
    })
    .await
    .unwrap();
    world.browser = Some(browser);
    assert_eq!(page.status, status, "{page:?}");
    let refused: weft_contracts::ApiError = serde_json::from_str(&page.body).unwrap();
    assert_eq!(refused.message, text);
}

/// Removes the server the last `weft servers connect` connected, by the id it printed: the scenario's ids come from
/// one counter that the allowance's own slots share.
#[given("I removed the server it connected")]
async fn removed_the_server_it_connected(world: &mut Weft) {
    let printed = world
        .history
        .iter()
        .rev()
        .find(|(command, _)| command.starts_with("weft servers connect"))
        .map(|(_, outcome)| outcome.stdout.clone())
        .expect("nobody ran `weft servers connect`");
    let id = printed
        .split(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
        .find(|word| word.starts_with("srv_"))
        .expect("`weft servers connect` printed no server id")
        .to_owned();
    let command = format!("weft servers remove {id}");
    let outcome = super::projects::weft(world, &command, crate::world::TOKEN).await;
    assert_eq!(outcome.code, 0, "`{command}` failed: {}", outcome.stderr);
    world.history.push((command, outcome));
}
