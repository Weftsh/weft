//! `sign-up.feature`: open sign-up (decision 0041) through the real control plane's GitHub sign-in, with the
//! scenario browser and the fake GitHub; the rest of its steps are `sign-in.feature`'s.

use cucumber::{then, when};

use super::sign_in::github_id;
use crate::browser::{AtGitHub, Browser};
use crate::world::Weft;

#[when(regex = r"^(\S+) signs in with GitHub in two browsers at once$")]
async fn signs_in_twice_at_once(world: &mut Weft, login: String) {
    let url = format!("{}/v1/auth/github", world.api.clone().expect("the control plane is not running"));
    // Both start before either is awaited, so their requests reach the control plane at once.
    let browsers: Vec<_> = (0..2)
        .map(|_| {
            let (url, login) = (url.clone(), login.clone());
            let github = std::sync::Arc::clone(
                world.github.as_ref().expect("the control plane has no GitHub sign-in"),
            );
            tokio::task::spawn_blocking(move || {
                let person = AtGitHub { github: &github, id: github_id(&login), login: &login, orgs: &[] };
                Browser::new().visit(&url, Some(&person))
            })
        })
        .collect();
    for browser in browsers {
        let page = browser.await.unwrap();
        // A sign-in that names nowhere lands on the dashboard, signed in (Sign out is offered).
        let api = url.trim_end_matches("/v1/auth/github");
        let rest = page.url.strip_prefix(api).unwrap_or("elsewhere");
        assert!(page.status == 200 && (rest == "/" || rest.is_empty()), "{page:?}");
        assert!(!page.body.contains("Signed in with GitHub as"), "{page:?}");
    }
}

#[then(regex = r"^(\S+) is on (\d+) teams?$")]
async fn is_on_teams(world: &mut Weft, login: String, count: usize) {
    let state = world.control_plane.as_ref().expect("the control plane is not running");
    let person = weft_testkit::github_account(&weft_domain::GitHubLogin::parse(&login).unwrap());
    let teams = state.accounts().memberships(&person).await.unwrap();
    assert_eq!(teams.len(), count, "{teams:?}");
}
