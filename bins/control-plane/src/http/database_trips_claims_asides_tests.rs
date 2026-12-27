//! What a claim does beside looking for work: it says that its server called, and asks about its agent's release, each in
//! one statement, and neither the event nor the release stands in the way of a job.

use axum::http::{Method, StatusCode, header};
use serde_json::json;
use weft_adapter_fakes::RecordingAnalytics;
use weft_application::ServerKeys;
use weft_domain::{Rollout, Stage, TeamId};
use weft_ports::RolloutStore as _;

use super::super::relay::{Relay, Trip, new_database, run};
use super::super::{MOST_CALLS, teams::NOW, teams::plane};
use super::ask;
use crate::http::router;
use crate::http::session_tests::send;

/// `specs/tla/FirstCall.tla`: before #1062 each looked whether its server was new before any had written that it is there.
#[tokio::test]
async fn a_server_whose_first_calls_arrive_at_once_is_said_to_connect_once_and_for_its_own_team() {
    let analytics = RecordingAnalytics::default();
    let state = plane(&new_database("first_calls").await).await.with_analytics(analytics.clone());
    let [ours, theirs] = ["team_default", "team_other"].map(|team| TeamId::parse(team).unwrap());
    let app = router(state.clone());
    let mut first = Vec::new();
    for n in 0..10 {
        let server = weft_domain::ServerId::parse(&format!("srv_{n}")).unwrap();
        let keys = [&ours, &theirs, &ours, &theirs].map(|team| {
            format!("Bearer {}", ServerKeys { auth: state.server_keys.as_ref() }.issue(team, &server))
        });
        let claim = async |key: &str| {
            let hello = Some(json!({"server": server.as_str(), "version": "0.1.0"}));
            send(&app, Method::POST, "/v1/agent/claim", &[(header::AUTHORIZATION, key)], hello).await.status
        };
        let [a, b, c, d] = &keys;
        let (a, b, c, d) = tokio::join!(claim(a), claim(b), claim(c), claim(d));
        assert_eq!((a, b), (c, d), "a team's two are answered alike");
        let (whose, answers) = if a == StatusCode::OK { (&ours, [a, b]) } else { (&theirs, [b, a]) };
        assert_eq!(answers, [StatusCode::OK, StatusCode::FORBIDDEN]);
        first.push((server.to_string(), state.analytics_id(whose).to_string()));
    }
    // One thread: what was sent on the side runs before this goes on.
    for _ in 0..50 {
        tokio::task::yield_now().await;
    }
    let connected = analytics.captured().into_iter().filter(|event| event.event == "server_connected");
    let mut said: Vec<_> =
        connected.map(|e| (e.properties["server"].as_str().to_owned(), e.distinct_id)).collect();
    said.sort();
    assert_eq!(said, first);
}

/// What `made` ran, without the pings and what a connection prepared.
fn ran(made: super::Counted) -> Vec<String> {
    let words = |trip| if let Trip::Ran(words) = trip { Some(words) } else { None };
    made.trips.into_iter().filter_map(words).collect()
}

#[tokio::test]
async fn a_claim_reads_the_fleet_beside_the_release_only_while_that_goes_out_in_stages() {
    let relay = Relay::to(&new_database("claim_release").await).await;
    let state = plane(&relay.url).await;
    let (rollouts, release) = (state.rollouts.clone(), state.release_version.clone());
    let app = router(state);
    let mut revision = None;
    let mut statements = Vec::new();
    for stage in [Stage::All, Stage::Canary] {
        let mut rollout = Rollout::new(&*release, NOW / 1000);
        rollout.stage = stage;
        // A server of the last hour, so that the stage goes on.
        rollout.took(
            (&weft_domain::ServerId::parse("srv_2").unwrap(), &TeamId::first()),
            "0.0.9",
            NOW / 1000,
        );
        revision = rollouts.save(&rollout, revision).await.unwrap();
        let mut made = None;
        for _ in 0..MOST_CALLS {
            relay.take();
            let hello = json!({"server": "srv_1", "version": &*release, "updates_itself": true});
            assert_eq!(ask(&app, "/v1/agent/claim", hello).await, json!({}));
            let counted = relay.take();
            if !counted.prepares() {
                made = Some(ran(counted));
                break;
            }
        }
        statements.push(made.expect("it prepares no more"));
        assert_eq!(rollouts.current().await.unwrap().unwrap().0.stage, stage, "still at its stage");
    }
    let [all, staged] = &statements[..] else { panic!("two stages") };
    let of_release = |made: &[String]| made.iter().filter(|words| words.contains("agent_rollout")).count();
    assert_eq!((of_release(all), of_release(staged)), (1, 1), "{statements:?}");
    let more: Vec<_> = staged.iter().filter(|words| !all.contains(words)).collect();
    assert_eq!(staged.len(), all.len() + 1, "{statements:?}");
    assert!(matches!(more[..], [fleet] if fleet.contains("last_seen >= $1")), "{more:?}");
}

/// The rollout alone cannot be read here: its table is gone from under the control plane.
#[tokio::test]
async fn a_job_is_handed_out_though_the_rollout_cannot_be_read() {
    let database = new_database("claim_unread_rollout").await;
    let state = plane(&database).await;
    let rollouts = state.rollouts.clone();
    let app = router(state);
    let hello = json!({"server": "srv_1", "memory_mb": 65536, "version": "0.0.9", "updates_itself": true});
    run(&database, "ALTER TABLE agent_rollouts RENAME TO gone").await;
    assert!(rollouts.current().await.is_err());
    ask(&app, "/v1/projects", json!({"name": "shop", "repo": "acme/shop"})).await;
    ask(&app, "/v1/projects/shop/deployments", json!({})).await;
    let given = ask(&app, "/v1/agent/claim", hello).await;
    assert_eq!((given["job"].is_object(), given.get("update")), (true, None), "{given}");
}
