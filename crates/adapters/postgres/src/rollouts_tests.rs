//! A rollout the release before this one wrote, or writes beside this one while the control plane itself is updated:
//! it knows no team of the servers that took it, and starts one rollout over another without its end (decision 0069).

use weft_domain::{AgentReport, Rollout, SOAK_SECONDS, ServerId, Stage, TeamId, Timestamp};
use weft_ports::{RolloutStore, ServerStore};

use crate::tests::{fresh, run};

#[test]
fn reads_a_rollout_the_release_before_wrote_with_each_servers_team_from_its_record() {
    run(async {
        let (stores, ()) = fresh().await;
        let (server, team) = (ServerId::parse("srv_1").unwrap(), TeamId::parse("team_b").unwrap());
        let report = AgentReport::new("0.1.0", None);
        assert!(stores.seen(&server, &team, &report, Timestamp::from_millis(1)).await.unwrap());
        let written = [
            "INSERT INTO agent_rollouts (id, revision, version, stage, halted, started_at, finished_at, \
             stage_at) VALUES (1, 3, '0.2.0', 'canary', false, 5000, 4000, 3000)",
            "INSERT INTO agent_rollout_servers (server, previous, taken_at, health) \
             VALUES ('srv_1', '0.1.0', 5001, 'healthy'), ('srv_forgotten', '0.1.0', 5002, 'unhealthy')",
        ];
        for statement in written {
            sqlx::query(statement).execute(&stores.pool).await.unwrap();
        }
        let (rollout, revision) = stores.current().await.unwrap().unwrap();
        let taken: Vec<_> =
            rollout.taken().iter().map(|(id, taken)| (id.as_str(), taken.team.as_str())).collect();
        assert_eq!(taken, [("srv_1", "team_b")], "one no longer known calls in no more");
        let times = (rollout.finished_at, rollout.stage_at);
        assert_eq!((revision, times), (3, (None, None)), "the end and the stage are the rollout's before it");
        assert_eq!(rollout.taken()[&server].healthy_at, None);
    });
}

/// It writes a rollout this one has written, as both run for a moment during a deploy, and knows neither time.
#[test]
fn a_control_plane_of_the_release_before_goes_on_with_a_rollout_this_one_wrote() {
    run(async {
        let (stores, ()) = fresh().await;
        let (server, team) = (ServerId::parse("srv_1").unwrap(), TeamId::parse("team_b").unwrap());
        let mut rollout = Rollout::new("0.2.0", 5_000);
        rollout.took((&server, &team), "0.1.0", 5_001);
        rollout.heard(&server, "0.2.0", None, 5_030);
        stores.save(&rollout, None).await.unwrap().unwrap();
        // The next rollout, over this one: the statements of the release before.
        let written = [
            "UPDATE agent_rollouts SET revision = revision + 1, version = '0.3.0', stage = 'canary', halted = false, \
             halted_because = NULL, started_at = 9000, finished_at = NULL WHERE id = 1 AND revision = 1",
            "INSERT INTO agent_rollout_servers (server, team, previous, taken_at, health, detail) \
             VALUES ('srv_1', 'team_b', '0.2.0', 9001, 'healthy', NULL) \
             ON CONFLICT (server) DO UPDATE SET team = EXCLUDED.team, previous = EXCLUDED.previous, \
             taken_at = EXCLUDED.taken_at, health = EXCLUDED.health, detail = EXCLUDED.detail",
        ];
        for statement in written {
            assert_eq!(sqlx::query(statement).execute(&stores.pool).await.unwrap().rows_affected(), 1);
        }
        let (mut rollout, _) = stores.current().await.unwrap().unwrap();
        let hour = 9_001 + SOAK_SECONDS;
        assert!(rollout.advance(&[], hour - 1).is_err(), "its hour is this rollout's, not the one's before");
        assert_eq!(rollout.advance(&[], hour), Ok(Stage::Early));
    });
}
