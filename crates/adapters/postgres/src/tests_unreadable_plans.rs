//! Of a team's plan, and of the servers counted against it, a row nobody can read is never none.

use weft_domain::{PlanStanding, TeamBilling};
use weft_ports::{BillingStore, BillingStoreError};
use weft_testkit::billing_store::save;

use super::*;

#[test]
fn a_plan_nobody_can_read_is_not_none_and_costs_no_other_of_the_teams_asked_for() {
    run(async {
        let (stores, ()) = fresh().await;
        let teams = ["team_1", "team_2", "team_3"].map(|team| TeamId::parse(team).unwrap());
        let lapsed =
            |team: &TeamId| TeamBilling { standing: PlanStanding::Lapsed, ..TeamBilling::new(team.clone()) };
        for team in &teams[..2] {
            save(&stores, &lapsed(team)).await;
        }
        sql(&stores, "UPDATE billing SET standing = 'by-the-moon' WHERE team = 'team_1'").await;
        let why = "a row in `billing` does not read back: by-the-moon".to_owned();
        let expected = [
            (teams[0].clone(), Err(BillingStoreError::Unavailable(why))),
            (teams[1].clone(), Ok(Some(lapsed(&teams[1])))),
            (teams[2].clone(), Ok(None)),
        ];
        assert_eq!(stores.billings_of(&teams).await.unwrap(), expected.into());
    });
}

/// As the count under a reservation has it (`server_cap.rs`).
#[test]
fn a_connection_whose_key_nobody_can_read_is_counted_all_the_same() {
    run(async {
        let (stores, ()) = fresh().await;
        sql(
            &stores,
            "INSERT INTO server_connections (id, team, host, ssh_user, port, public_key, created_at) \
             VALUES ('srv_a', 'team_1', '203.0.113.9', 'root', 22, 'a key without its other half', 1)",
        )
        .await;
        let team = TeamId::parse("team_1").unwrap();
        assert_eq!(stores.connections(&team).await.unwrap(), []);
        let counted = stores.connection_ids_of(std::slice::from_ref(&team)).await.unwrap();
        assert_eq!(counted, [(team, ServerId::parse("srv_a").unwrap())]);
    });
}
