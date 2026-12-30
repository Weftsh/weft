//! `app_key.get` and `marketplace.list` on a real Postgres: what a team is to have for their trips to be counted
//! and the same answers as from the stores in memory (decision 0265).

use std::collections::BTreeSet;

use weft_domain::marketplace::{BackupKey, MarketplaceBackupConfig};
use weft_domain::{BucketPlace, EnvTarget, TeamId, Timestamp};
use weft_ports::{MarketplaceStore, NewLink};
use weft_testkit::marketplace_store::service;

use super::super::project_list_teams_tests::plane;
use super::super::settings_and_market_teams_tests::Kept;
use super::super::tests;
use super::relay::new_database;
use super::teams;
use crate::state::{AppState, Postgres};

/// Gives each of `two_teams` as many as `size` services, each linked to a project of its own, with its backups set up, and
/// has each production's key rotated once.
pub(super) async fn with_services(state: &AppState<Postgres>, size: usize) {
    let services = &*state.marketplace;
    for login in ["octocat", "hubot"] {
        let team = TeamId::parse(&format!("team_{login}")).unwrap();
        for i in 0..size {
            let project = state.projects().get(&team, &format!("app-{i}")).await.unwrap().id;
            state.production_keys().rotate(&project, login).await.unwrap();
            let made = service(team.as_str(), &format!("db-{i}"), &format!("svc_{login}_{i}"));
            services.create(made.clone()).await.unwrap();
            let link = NewLink { project, targets: EnvTarget::ALL.into(), variables: Vec::new() };
            services.link(&team, &made.name, link).await.unwrap().unwrap();
            let backups = MarketplaceBackupConfig {
                service: made.id,
                team: team.clone(),
                place: BucketPlace::parse("https://s3.example.com", "auto", "backups", None).unwrap(),
                key: BackupKey::Own {
                    access_key: "AKIAEXAMPLE".to_owned(),
                    sealed_secret: b"sealed".to_vec(),
                },
                schedule: None,
                connected_at: Timestamp::from_millis(1),
            };
            services.set_backup_config(backups).await.unwrap();
        }
        let made = services.of_team(&team).await.unwrap();
        let linked: BTreeSet<_> =
            made.iter().flat_map(|made| &made.links).map(|link| &link.project).collect();
        let backed = services.backups_to(&team).await.unwrap();
        assert_eq!((made.len(), linked.len(), backed.len()), (size, size, size));
    }
}

#[tokio::test]
async fn postgres_shows_keys_and_services_as_the_stores_in_memory_do_to_two_teams_with_the_same_names() {
    let alike = tests::state();
    let mut state = teams::plane(&new_database("keys_two").await).await;
    state.domains = alike.domains.clone();
    let (kept, memory) = (plane(state), plane(alike));
    let (ours, expected) = (Kept::of(&kept, "octocat").await, Kept::of(&memory, "octocat").await);
    let alone = expected.told().await;
    assert_eq!(ours.told().await, alone, "alone");
    let (theirs, others) = (Kept::of(&kept, "hubot").await, Kept::of(&memory, "hubot").await);
    assert_eq!(ours.told().await, alone, "beside another team");
    assert_eq!(theirs.told().await, others.told().await);
}
