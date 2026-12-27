//! Servers whose claims were all cut off at once, as a control plane that starts again does, come apart (decision 0043,
//! "Servers call in at moments of their own").

use std::sync::Arc;

use tokio::time::Instant;

use super::*;

const SERVERS: usize = 100;

/// The test's clock, which goes as its timers do.
struct Timers(Instant);

impl weft_ports::Clock for Timers {
    fn now(&self) -> Timestamp {
        Timestamp::from_millis(1_800_000_000_000).plus(self.0.elapsed())
    }
}

/// When each of three claims in a row ended, of every server, where all make their first at the same moment and nothing
/// changes meanwhile.
async fn three_in_a_row(path: &'static str) -> Vec<[Duration; 3]> {
    let mut state = state();
    let started = Instant::now();
    state.clock = Arc::new(Timers(started));
    let app = router(state.clone());
    let mut servers = Vec::new();
    for n in 0..SERVERS {
        let server = format!("srv_{n}");
        let key = key_of(&state, "team_default", &server);
        let hello = json!({"server": server});
        call(&app, Method::POST, "/v1/agent/claim", Some(hello), Some(&key)).await;
        servers.push((server, key));
    }
    let mut claims = Vec::new();
    for (server, key) in servers {
        let (etag, _) = routes_of(&app, &key, &server).await;
        let body = json!({"server": server, "most": 8, "wait_seconds": 20, "routes": etag});
        let app = app.clone();
        claims.push(tokio::spawn(async move {
            let mut ends = [Duration::ZERO; 3];
            for end in &mut ends {
                let (status, answer) = call(&app, Method::POST, path, Some(body.clone()), Some(&key)).await;
                assert_eq!(status, StatusCode::OK, "{answer}");
                assert!(answer.get("changed").is_none(), "{answer}");
                *end = started.elapsed();
            }
            ends
        }));
    }
    let mut all = Vec::new();
    for claim in claims {
        all.push(claim.await.unwrap());
    }
    all
}

fn come_apart(all: &[[Duration; 3]]) {
    for turn in 0..3 {
        let mut ends: Vec<Duration> = all.iter().map(|ends| ends[turn]).collect();
        ends.sort();
        let over = ends[SERVERS - 1] - ends[0];
        assert!(over >= Duration::from_secs(15), "claim {turn} of every server ended within {over:?}");
        let within = |from: Duration| {
            ends.iter().filter(|end| (from..from + Duration::from_secs(1)).contains(*end)).count()
        };
        let most = ends.iter().map(|end| within(*end)).max().unwrap();
        assert!(most <= 15, "{most} claims ended in one second of claim {turn}");
    }
    for [first, second, third] in all {
        for held in [*first, *second - *first, *third - *second] {
            assert!(held >= Duration::from_secs(2), "an agent takes {held:?} for a claim that was not held");
            assert!(held <= Duration::from_secs(20), "{held:?}");
        }
        assert!(*third - *second >= Duration::from_secs(18), "apart, and yet held {:?}", *third - *second);
    }
}

#[tokio::test(start_paused = true)]
async fn servers_that_all_claim_work_at_once_come_apart() {
    come_apart(&three_in_a_row("/v1/agent/claim").await);
}

#[tokio::test(start_paused = true)]
async fn servers_that_all_claim_deliveries_at_once_come_apart() {
    come_apart(&three_in_a_row("/v1/agent/deliveries/claim").await);
}
