//! A rollout the release before this one wrote, or writes beside this one while the control plane itself is updated:
//! it knows no team of the servers that took it, and starts one rollout over another without its end (decision 0069).

use weft_domain::{AgentReport, ServerId, TeamId, Timestamp};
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
            "INSERT INTO agent_rollouts (id, revision, version, stage, halted, started_at, finished_at) \
             VALUES (1, 3, '0.2.0', 'canary', false, 5000, 4000)",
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
        assert_eq!((revision, rollout.finished_at), (3, None), "the end is the rollout's before it");
    });
}
