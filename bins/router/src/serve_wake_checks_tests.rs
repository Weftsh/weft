//! An uptime check, and the agent's look after a release (decision 0069), of an app whose build has routes, middleware
//! or a prerendered front page: it wakes no app there either, and is no visit (decision 0055).

use weft_domain::{
    BuildOutput, ConfigKind, DeploySpec, OutputRoute, Prerender, RouteEntry, Service, ServiceKind, Transform,
    TransformKey, TransformOp, TransformScope,
};

use super::*;
use crate::comes_to::{DONE_WITHIN, comes_to};

const HOST: &str = "feature--shop.weft.test";

/// `rev_1` as a build output whose front page is the function `home`, prerendered as `prerender` says if it is, behind
/// a route that takes the caller's user agent off when `hides_agent`.
fn built(dir: &TempDir, prerender: Option<Prerender>, hides_agent: bool) {
    let mut spec = DeploySpec::empty(ConfigKind::BuildOutput);
    spec.build.output_directory = Some(".vercel/output/static".into());
    let command = "node .weft/function-host.mjs".to_owned();
    spec.services.push(Service { name: "web".to_owned(), command, kind: ServiceKind::Web });
    let hides = Transform {
        env: Vec::new(),
        scope: TransformScope::RequestHeaders,
        op: TransformOp::Delete,
        key: Some(TransformKey::Named("user-agent".to_owned())),
        args: Vec::new(),
        fallback: false,
    };
    let first = RouteEntry {
        src: ".*".to_owned(),
        continue_after: true,
        transforms: if hides_agent { vec![hides] } else { Vec::new() },
        ..RouteEntry::default()
    };
    let home = RouteEntry { src: "^/$".to_owned(), dest: Some("/home".to_owned()), ..RouteEntry::default() };
    spec.output = Some(BuildOutput {
        routes: vec![OutputRoute::Route(first), OutputRoute::Route(home)],
        functions: vec!["home".to_owned()],
        prerenders: prerender.map(|prerender| ("home".to_owned(), prerender)).into_iter().collect(),
        ..BuildOutput::default()
    });
    std::fs::create_dir_all(dir.path().join("builds/prj_1/rev_1/.vercel/output/static")).unwrap();
    let spec = serde_json::to_string(&spec).unwrap();
    std::fs::write(dir.path().join("builds/prj_1/rev_1.deploy.json"), spec).unwrap();
}

/// A page fresh for a minute, whose function is told no header of the visitor's.
fn page() -> Prerender {
    Prerender { expiration: Some(60), allow_header: Some(Vec::new()), ..Prerender::default() }
}

/// What the router answers `request`: whether as for an app asleep, how the page was found, and its body.
async fn sent(state: &Arc<RouterState>, request: Request) -> (bool, Option<String>, String) {
    let answer = router(Arc::clone(state)).oneshot(request).await.unwrap();
    let found = answer.headers().get("x-vercel-cache").map(|found| found.to_str().unwrap().to_owned());
    let asleep = answer.headers().contains_key("x-weft-frozen");
    let (status, body) = text(answer).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    (asleep, found, body)
}

/// Until 25 December 2026 the page was rendered for the check with the headers `allowHeader` passes, which left its
/// user agent out: the app was woken as for a visitor. Where the agent was passed, what the router says of an app
/// asleep was kept as the page.
#[tokio::test]
async fn a_check_wakes_no_app_whose_prerendered_front_page_is_not_kept() {
    for allow_header in [Some(Vec::new()), None] {
        let (dir, agent) = server(&["prj_1/rev_1"]).await;
        built(&dir, Some(Prerender { allow_header, ..page() }), false);
        let state = state(&dir, &agent, &Arc::new(ManualClock::at(0)));
        state.say_hello().await;
        assert!(sent(&state, check(HOST)).await.0, "said to be asleep");
        assert_eq!(agent.said(), ["hello"], "the check woke the app");
        let visited = sent(&state, get(HOST, false)).await;
        assert_eq!(visited, (false, Some("MISS".to_owned()), "hello from the app".to_owned()));
    }
}

#[tokio::test]
async fn a_check_of_a_stale_prerendered_front_page_is_answered_with_it_and_wakes_nothing() {
    let (dir, agent) = server(&[]).await;
    built(&dir, Some(page()), false);
    let clock = Arc::new(ManualClock::at(0));
    let state = state(&dir, &agent, &clock);
    state.say_hello().await;
    sent(&state, get(HOST, false)).await;
    clock.advance(Duration::from_secs(61));
    state.freeze_idle_apps().await;
    assert_eq!(agent.said(), ["hello", "freeze prj_1/rev_1"]);
    let stale = (false, Some("STALE".to_owned()), "hello from the app".to_owned());
    assert_eq!(sent(&state, check(HOST)).await, stale);
    // Longer than a render behind it takes to ask for the app.
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(agent.said(), ["hello", "freeze prj_1/rev_1"], "the check woke the app");
    // A visitor's render behind the same page does.
    assert_eq!(sent(&state, get(HOST, false)).await, stale);
    let woken = |said: &Vec<String>| said.last().is_some_and(|said| said == "wake prj_1/rev_1");
    comes_to(DONE_WITHIN, "what the agent was told", async || agent.said(), woken).await;
}

/// Checks an open app every half minute for a minute; says what the agent was told.
async fn checked_for_a_minute(prerender: Option<Prerender>, hides_agent: bool) -> Vec<String> {
    let (dir, agent) = server(&[]).await;
    built(&dir, prerender, hides_agent);
    let clock = Arc::new(ManualClock::at(0));
    let state = state(&dir, &agent, &clock);
    state.say_hello().await;
    state.freeze_idle_apps().await;
    for _ in 0..2 {
        clock.advance(Duration::from_secs(30));
        let (asleep, _, body) = sent(&state, check(HOST)).await;
        assert_eq!((asleep, body.as_str()), (false, "hello from the app"));
        state.freeze_idle_apps().await;
    }
    agent.said()
}

#[tokio::test]
async fn a_check_is_no_visit_to_an_app_with_a_prerendered_front_page() {
    assert_eq!(checked_for_a_minute(Some(page()), false).await, ["hello", "freeze prj_1/rev_1"]);
}

#[tokio::test]
async fn a_check_stays_one_whatever_the_builds_routes_make_of_its_headers() {
    assert_eq!(checked_for_a_minute(None, true).await, ["hello", "freeze prj_1/rev_1"]);
}
