//! Takedowns on Postgres, with the reputation check and the operator at once (`specs/tla/Takedown.tla`).

use weft_domain::abuse::{Takedown, TakenDownBy};
use weft_domain::{ProjectId, Timestamp};
use weft_ports::{AbuseStore, TellsOfTakedowns};
use weft_testkit::tells_of_servers::word;

use super::{fresh, run};

/// The check's takedown racing the operator taking the same project down and restoring it: whichever order they
/// land in, the operator's restore has the last word, as `OperatorHasTheLastWord` says. A check that read the
/// project's standing first and wrote later (the must-fail config) would leave some of these down.
#[test]
fn the_check_never_undoes_a_restore_made_while_it_runs() {
    run(async {
        let (stores, ()) = fresh().await;
        let at = Timestamp::from_millis(1_800_000_000_000);
        let tasks: Vec<_> = (0..40)
            .map(|n| {
                let project = ProjectId::parse(&format!("prj_{n}")).unwrap();
                let listed = Takedown {
                    project: project.clone(),
                    by: TakenDownBy::Check,
                    reason: "Listed".into(),
                    at,
                };
                let phishing =
                    Takedown { by: TakenDownBy::Operator, reason: "Phishing".into(), ..listed.clone() };
                let (check, operator) = (stores.clone(), stores.clone());
                let checking = tokio::spawn(async move {
                    let took = word(1, "took it down");
                    check.take_down_unless_cleared(&check, &listed, &took).await.unwrap()
                });
                let restoring = tokio::spawn(async move {
                    operator.take_down(&operator, &phishing, &word(1, "took it down")).await.unwrap();
                    operator.restore(&operator, &project, &word(2, "put it back")).await.unwrap()
                });
                (checking, restoring)
            })
            .collect();
        for (n, (checking, restoring)) in tasks.into_iter().enumerate() {
            checking.await.unwrap();
            assert!(restoring.await.unwrap(), "the operator's own takedown is there to restore");
            let project = ProjectId::parse(&format!("prj_{n}")).unwrap();
            assert_eq!(
                stores.takedown_of(&project).await.unwrap(),
                None,
                "prj_{n} is down after its restore"
            );
        }
    });
}
