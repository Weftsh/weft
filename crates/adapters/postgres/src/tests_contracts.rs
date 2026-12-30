//! Every port contract the Postgres stores pass, each case on a fresh database.

use super::*;

#[path = "tests_idempotency.rs"]
mod idempotency_races;
#[path = "tests_marketplace_gone.rs"]
mod marketplace_gone;
#[path = "tests_marketplace.rs"]
mod marketplace_races;
#[path = "tests_marketplace_service.rs"]
mod marketplace_service;

/// One fresh database as the services, the variables their links write and the projects those are to.
async fn linked() -> ((PgStores, PgStores, PgStores), ()) {
    let (stores, ()) = fresh().await;
    ((stores.clone(), stores.clone(), stores), ())
}

/// One fresh database, as the store of a change and as the store of the activity log it is told in.
async fn fresh_twice() -> ((PgStores, PgStores), ()) {
    let (stores, ()) = fresh().await;
    ((stores.clone(), stores), ())
}

/// One fresh database as the services and all that a delete of one of them reaches.
async fn whole() -> ((PgStores, PgStores, PgStores, PgStores, PgStores), ()) {
    let (stores, ()) = fresh().await;
    ((stores.clone(), stores.clone(), stores.clone(), stores.clone(), stores), ())
}

weft_testkit::project_store_contract!(async fresh(), run);
weft_testkit::account_store_contract!(async fresh(), run);
weft_testkit::invitation_store_contract!(async fresh(), run);
weft_testkit::deployment_store_contract!(async fresh(), run);
weft_testkit::removed_deployments_contract!(async fresh(), run);
weft_testkit::named_deployments_contract!(async fresh(), run);
weft_testkit::deployment_history_contract!(async fresh(), run);
weft_testkit::deleted_branches_contract!(async fresh(), run);
weft_testkit::bucket_passes_contract!(async fresh(), run);
weft_testkit::job_queue_contract!(async fresh(), run);
weft_testkit::server_store_contract!(async fresh(), run);
weft_testkit::keyed_servers_contract!(async fresh(), run);
weft_testkit::install_key_store_contract!(async fresh(), run);
weft_testkit::ssh_install_store_contract!(async fresh(), run);
weft_testkit::keyed_revisions_contract!(async fresh(), run);
weft_testkit::move_store_contract!(async fresh(), run);
weft_testkit::spread_store_contract!(async fresh(), run);
weft_testkit::figure_store_contract!(async fresh(), run);
weft_testkit::edge_store_contract!(async fresh(), run);
weft_testkit::challenge_store_contract!(async fresh(), run);
weft_testkit::published_name_store_contract!(async fresh(), run);
weft_testkit::billing_store_contract!(async fresh(), run);
weft_testkit::stripe_event_store_contract!(async fresh(), run);
weft_testkit::allowance_store_contract!(async fresh(), run);
weft_testkit::referral_store_contract!(async fresh(), run);
weft_testkit::abuse_store_contract!(async fresh(), run);
weft_testkit::env_store_contract!(async fresh(), run);
weft_testkit::log_store_contract!(async fresh(), run);
weft_testkit::metric_store_contract!(async fresh(), run);
weft_testkit::disk_write_store_contract!(async fresh(), run);
weft_testkit::app_state_store_contract!(async fresh(), run);
weft_testkit::hygiene_store_contract!(async fresh(), run);
weft_testkit::tells_of_billing_contract!(async fresh_twice(), run);
weft_testkit::tells_of_clouds_contract!(async fresh_twice(), run);
weft_testkit::tells_of_domains_contract!(async fresh_twice(), run);
weft_testkit::tells_of_edges_contract!(async fresh_twice(), run);
weft_testkit::tells_of_moves_contract!(async fresh_twice(), run);
weft_testkit::tells_of_rollout_contract!(async fresh_twice(), run);
weft_testkit::tells_of_servers_contract!(async fresh_twice(), run);
weft_testkit::tells_of_spreads_contract!(async fresh_twice(), run);
weft_testkit::tells_of_takedowns_contract!(async fresh_twice(), run);
weft_testkit::uptime_store_contract!(async fresh_twice(), run);
weft_testkit::background_job_store_contract!(async fresh(), run);
weft_testkit::domain_store_contract!(async fresh(), run);
weft_testkit::bypass_store_contract!(async fresh(), run);
weft_testkit::share_link_store_contract!(async fresh(), run);
weft_testkit::app_key_store_contract!(async fresh(), run);
weft_testkit::network_store_contract!(async fresh(), run);
weft_testkit::marketplace_store_contract!(async fresh(), run);
weft_testkit::marketplace_links_contract!(async linked(), run);
weft_testkit::marketplace_room_contract!(async fresh_twice(), run);
weft_testkit::marketplace_gone_contract!(async fresh_twice(), run);
weft_testkit::server_services_contract!(async fresh_twice(), run);
weft_testkit::marketplace_work_contract!(async fresh(), run);
weft_testkit::marketplace_schedule_contract!(async fresh_twice(), run);
weft_testkit::marketplace_last_backup_contract!(async whole(), run);
weft_testkit::cloud_store_contract!(async fresh(), run);
weft_testkit::activity_store_contract!(async fresh(), run);
weft_testkit::alert_store_contract!(async fresh(), run);
weft_testkit::idempotency_store_contract!(async fresh(), run);
weft_testkit::installation_store_contract!(async fresh(), run);
weft_testkit::storage_store_contract!(async fresh(), run);
weft_testkit::rollout_store_contract!(async fresh(), run);
weft_testkit::change_feed_contract!(async two_feeds(), run);
weft_testkit::sealed_values_contract!(Variables; async fresh(), run);
weft_testkit::sealed_values_contract!(SshKeys; async fresh(), run);
weft_testkit::sealed_values_contract!(CloudTokens; async fresh(), run);
weft_testkit::sealed_values_contract!(BucketSecrets; async fresh(), run);
weft_testkit::sealed_values_contract!(ServicePasswords; async fresh(), run);
weft_testkit::sealed_values_contract!(BackupSecrets; async fresh(), run);
weft_testkit::sealed_values_contract!(Answers; async fresh(), run);
weft_testkit::webhook_store_contract!(async fresh(), run);
weft_testkit::missing_webhooks_contract!(async fresh(), run);
weft_testkit::left_out_webhooks_contract!(async fresh(), run);
weft_testkit::sealed_values_contract!(WebhookSecrets; async fresh(), run);

#[path = "tests_webhooks.rs"]
mod webhooks;
