//! The `AppStateStore` contract: `weft_testkit::app_state_store_contract!((store, guard))`.

use std::time::Duration;

use weft_domain::{
    Awake, OverMemory, ProjectId, SaidTls, ServerApp, ServerApps, ServerId, ServerTls, StandsInFor, TeamId,
    Timestamp,
};
use weft_ports::AppStateStore;

/// 6 December 2026, in milliseconds.
const NOW: Timestamp = Timestamp::from_millis(1_796_580_000_000);

fn team(id: &str) -> TeamId {
    TeamId::parse(id).unwrap()
}

fn app(revision: &str, awake: Awake) -> ServerApp {
    ServerApp {
        project: ProjectId::parse("prj_shop").unwrap(),
        revision: revision.to_owned(),
        awake,
        last_visit: Some(NOW.minus(Duration::from_secs(600))),
        freeze_after: Some(Duration::from_secs(900)),
        stands_in_for: None,
        over_memory: None,
    }
}

fn said(server: &str, at: Timestamp, apps: Vec<ServerApp>) -> ServerApps {
    ServerApps { server: ServerId::parse(server).unwrap(), at, apps, tls: ServerTls::default() }
}

fn sorted(mut read: Vec<ServerApps>) -> Vec<ServerApps> {
    read.sort_by(|a, b| a.server.cmp(&b.server));
    read
}

pub async fn keeps_a_servers_word_and_reads_it_back(store: &impl AppStateStore) {
    let word = said("srv_a", NOW, vec![app("rev_1", Awake::Running), app("rev_2", Awake::Frozen)]);
    store.record(&team("team_a"), word.clone()).await.unwrap();
    assert_eq!(store.read(&team("team_a"), NOW).await.unwrap(), [word]);
}

pub async fn keeps_an_app_that_never_freezes_and_one_its_router_has_not_seen(store: &impl AppStateStore) {
    let production = ServerApp { freeze_after: None, ..app("rev_1", Awake::Running) };
    let unseen = ServerApp { last_visit: None, ..app("rev_2", Awake::Waking) };
    let word = said("srv_a", NOW, vec![production, unseen]);
    store.record(&team("team_a"), word.clone()).await.unwrap();
    assert_eq!(store.read(&team("team_a"), NOW).await.unwrap(), [word]);
}

/// One served while its server builds the deployment production points at (decision 0036), before a build of it there
/// failed and after.
pub async fn keeps_the_deployment_an_app_is_served_in_place_of(store: &impl AppStateStore) {
    let stands_in =
        |failed: Option<&str>| StandsInFor { revision: "rev_9".to_owned(), failed: failed.map(Into::into) };
    for failed in [None, Some("npm run build exited 1")] {
        let app = ServerApp { stands_in_for: Some(stands_in(failed)), ..app("rev_1", Awake::Running) };
        let word = said("srv_a", NOW, vec![app]);
        store.record(&team("team_a"), word.clone()).await.unwrap();
        assert_eq!(store.read(&team("team_a"), NOW).await.unwrap(), [word]);
    }
}

pub async fn keeps_that_an_app_went_over_its_memory_until_the_servers_next_word(store: &impl AppStateStore) {
    let a = team("team_a");
    let over = OverMemory { last: NOW.minus(Duration::from_secs(240)), limit_mb: 128, times: 3 };
    let went_over = ServerApp { over_memory: Some(over), ..app("rev_1", Awake::Running) };
    let word = said("srv_a", NOW, vec![went_over, app("rev_2", Awake::Running)]);
    store.record(&a, word.clone()).await.unwrap();
    assert_eq!(store.read(&a, NOW).await.unwrap(), [word]);
    let next = said("srv_a", NOW.plus(Duration::from_secs(1)), vec![app("rev_1", Awake::Running)]);
    store.record(&a, next.clone()).await.unwrap();
    assert_eq!(store.read(&a, NOW).await.unwrap(), [next], "it says nothing of it any more");
}

pub async fn keeps_what_a_server_says_of_its_certificates_whatever_it_serves(store: &impl AppStateStore) {
    let a = team("team_a");
    let active =
        SaidTls { state: "active".to_owned(), not_after: Some(NOW.as_millis()), ..SaidTls::default() };
    let waiting = SaidTls {
        state: "waiting_dns".to_owned(),
        detail: Some("it does not lead here".to_owned()),
        retry_at: Some(NOW.as_millis()),
        observed: vec!["198.51.100.10".to_owned()],
        expected: vec!["203.0.113.50".to_owned(), "2001:db8::50".to_owned()],
        ..SaidTls::default()
    };
    let refused = SaidTls { state: "refused".to_owned(), failures: Some(3), ..SaidTls::default() };
    let tls = |said: [&SaidTls; 2]| {
        let named = said.into_iter().zip(["api.example.com", "shop.example.com"]);
        ServerTls::held(named.map(|(said, host)| SaidTls { host: host.to_owned(), ..said.clone() }))
    };
    let apps = vec![app("rev_1", Awake::Running), app("rev_2", Awake::Frozen), app("rev_3", Awake::Running)];
    let serving = ServerApps { tls: tls([&active, &waiting]), ..said("srv_a", NOW, apps) };
    let idle = ServerApps { tls: tls([&refused, &active]), ..said("srv_b", NOW, Vec::new()) };
    store.record(&a, serving.clone()).await.unwrap();
    store.record(&a, idle.clone()).await.unwrap();
    assert_eq!(sorted(store.read(&a, NOW).await.unwrap()), [serving, idle]);

    let later = said("srv_b", NOW.plus(Duration::from_secs(1)), Vec::new());
    store.record(&a, later.clone()).await.unwrap();
    assert_eq!(
        store.read(&a, later.at).await.unwrap(),
        [later],
        "its last word replaces its certificates too"
    );
}

pub async fn keeps_a_servers_last_word_in_place_of_all_it_said_before(store: &impl AppStateStore) {
    let a = team("team_a");
    store
        .record(&a, said("srv_a", NOW, vec![app("rev_1", Awake::Running), app("rev_2", Awake::Running)]))
        .await
        .unwrap();
    let last = said("srv_a", NOW.plus(Duration::from_secs(1)), vec![app("rev_2", Awake::Frozen)]);
    store.record(&a, last.clone()).await.unwrap();
    assert_eq!(store.read(&a, NOW).await.unwrap(), [last], "rev_1 is served there no more");
}

pub async fn never_puts_an_older_word_back(store: &impl AppStateStore) {
    let a = team("team_a");
    let newer = said("srv_a", NOW, vec![app("rev_1", Awake::Frozen)]);
    store.record(&a, newer.clone()).await.unwrap();
    store
        .record(&a, said("srv_a", NOW.minus(Duration::from_secs(1)), vec![app("rev_1", Awake::Running)]))
        .await
        .unwrap();
    assert_eq!(store.read(&a, NOW).await.unwrap(), [newer]);
}

pub async fn reads_only_the_words_said_since(store: &impl AppStateStore) {
    let a = team("team_a");
    store
        .record(&a, said("srv_old", NOW.minus(Duration::from_secs(1)), vec![app("rev_1", Awake::Running)]))
        .await
        .unwrap();
    let fresh = said("srv_new", NOW, vec![app("rev_2", Awake::Running)]);
    store.record(&a, fresh.clone()).await.unwrap();
    assert_eq!(store.read(&a, NOW).await.unwrap(), [fresh]);
}

pub async fn keeps_each_server_apart(store: &impl AppStateStore) {
    let a = team("team_a");
    let (one, two) = (said("srv_a", NOW, vec![app("rev_1", Awake::Running)]), said("srv_b", NOW, vec![]));
    store.record(&a, one.clone()).await.unwrap();
    store.record(&a, two.clone()).await.unwrap();
    assert_eq!(sorted(store.read(&a, NOW).await.unwrap()), [one, two]);
}

pub async fn keeps_teams_apart(store: &impl AppStateStore) {
    store.record(&team("team_a"), said("srv_a", NOW, vec![app("rev_1", Awake::Running)])).await.unwrap();
    assert!(store.read(&team("team_b"), NOW).await.unwrap().is_empty());
}

pub async fn takes_text_whatever_a_program_put_in_it(store: &impl AppStateStore) {
    let host = SaidTls {
        host: "shop.example.com".to_owned(),
        state: "refused".to_owned(),
        detail: Some(crate::HOSTILE.to_owned()),
        failures: Some(1),
        ..SaidTls::default()
    };
    let apps = vec![app("rev_1", Awake::Running)];
    let word = ServerApps { tls: ServerTls::held([host]), ..said("srv_a", NOW, apps) };
    store.record(&team("team_a"), word.clone()).await.unwrap();
    let read = store.read(&team("team_a"), NOW).await.unwrap().remove(0);
    assert_eq!(read, word);
    let detail = read.tls.iter().find_map(|host| host.trouble()).map(|trouble| trouble.detail.as_str());
    let shown = crate::HOSTILE_KEPT.replace('\u{1b}', " ");
    assert_eq!(detail, Some(shown.as_str()), "nothing in it that a terminal acts on");
}

/// The operator's agent token may name any server (decision 0041): a word said for a team that is not the server's leaves
/// the row, and the apps under it, the team's whose server it is.
pub async fn another_teams_server_word_does_not_take_over_the_row(store: &impl AppStateStore) {
    let (a, b) = (team("team_a"), team("team_b"));
    let word = said("srv_a", NOW, vec![app("rev_1", Awake::Running)]);
    store.record(&a, word.clone()).await.unwrap();
    let theirs = said("srv_a", NOW.plus(Duration::from_secs(1)), vec![app("rev_2", Awake::Frozen)]);
    store.record(&b, theirs).await.unwrap();
    assert_eq!(store.read(&a, NOW).await.unwrap(), [word]);
    assert!(store.read(&b, NOW).await.unwrap().is_empty(), "the server is not theirs");
    let next = said("srv_a", NOW.plus(Duration::from_secs(2)), vec![app("rev_3", Awake::Running)]);
    store.record(&a, next.clone()).await.unwrap();
    assert_eq!(store.read(&a, NOW).await.unwrap(), [next], "its own team's next word is kept as before");
}

#[macro_export]
macro_rules! app_state_store_contract {
    (async $make:expr, $run:path) => {
        mod app_state_store_contract {
            #[allow(unused_imports)]
            use super::*;
            $crate::__contract_cases!(app_state_store; async $make, $run;
                keeps_a_servers_word_and_reads_it_back,
                keeps_an_app_that_never_freezes_and_one_its_router_has_not_seen,
                keeps_the_deployment_an_app_is_served_in_place_of,
                keeps_that_an_app_went_over_its_memory_until_the_servers_next_word,
                keeps_what_a_server_says_of_its_certificates_whatever_it_serves,
                keeps_a_servers_last_word_in_place_of_all_it_said_before, never_puts_an_older_word_back,
                reads_only_the_words_said_since, takes_text_whatever_a_program_put_in_it, keeps_each_server_apart,
                keeps_teams_apart, another_teams_server_word_does_not_take_over_the_row);
        }
    };
    ($make:expr) => {
        mod app_state_store_contract {
            #[allow(unused_imports)]
            use super::*;
            $crate::__contract_cases!(app_state_store; sync $make;
                keeps_a_servers_word_and_reads_it_back,
                keeps_an_app_that_never_freezes_and_one_its_router_has_not_seen,
                keeps_the_deployment_an_app_is_served_in_place_of,
                keeps_that_an_app_went_over_its_memory_until_the_servers_next_word,
                keeps_what_a_server_says_of_its_certificates_whatever_it_serves,
                keeps_a_servers_last_word_in_place_of_all_it_said_before, never_puts_an_older_word_back,
                reads_only_the_words_said_since, takes_text_whatever_a_program_put_in_it, keeps_each_server_apart,
                keeps_teams_apart, another_teams_server_word_does_not_take_over_the_row);
        }
    };
}
