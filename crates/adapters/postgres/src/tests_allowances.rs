//! A team's daily allowance on Postgres, taken from many connections at once.

use weft_domain::allowance::Added;
use weft_domain::{TeamId, Timestamp};
use weft_ports::{AllowanceStore, Took};

use super::{fresh, run};

#[test]
fn takes_at_once_never_pass_the_allowance() {
    run(async {
        let (stores, ()) = fresh().await;
        let team = TeamId::parse("team_a").unwrap();
        let now = Timestamp::from_millis(400 * 24 * 3_600_000);
        // Every task started before any is awaited, so they race (a lazy `map` awaited in turn would not).
        let tasks: Vec<_> = (0..24)
            .map(|n| {
                let (stores, team) = (stores.clone(), team.clone());
                tokio::spawn(
                    async move { stores.take(&team, Added::Project, 3, now, &format!("alw_{n}")).await },
                )
            })
            .collect();
        let mut slots = 0;
        for task in tasks {
            if task.await.unwrap().unwrap() == Took::Slot {
                slots += 1;
            }
        }
        assert_eq!(slots, 3, "of 24 takes at once, exactly the allowance find a slot");
    });
}
