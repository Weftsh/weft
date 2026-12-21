//! Weft's names in DNS (decision 0050): the zone brought to where apps run every half minute and as soon as
//! anything changes, on every control plane, with no lock between them (`specs/tla/Names.tla`).

use std::collections::BTreeSet;
use std::time::Duration;

use weft_application::{Names, NamesError, Pass};
use weft_domain::OurDomains;
use weft_ports::Dns;

pub use crate::names_settings::{
    CLOUDFLARE_SETTLE, DIGITALOCEAN_SETTLE, Publisher, ROUTE53_SETTLE, Settings,
};
use crate::state::{AppState, Stores};

/// How often the zone is brought up to date when nothing announces a change: what a server going quiet, which
/// nothing announces, waits for at most.
pub const EVERY: Duration = Duration::from_secs(30);

/// One pass: what it changed in `dns`, or why it could not finish.
pub async fn publish_once<S: Stores, D: Dns>(
    state: &AppState<S>,
    dns: &D,
    private: bool,
) -> Result<Pass, NamesError> {
    let domains = OurDomains { platform: &state.domains.platform, previews: &state.domains.previews };
    let names = Names {
        projects: &*state.projects,
        deployments: &*state.deployments,
        servers: &*state.servers,
        dns,
        abuse: &*state.reports,
        domains,
        private,
    };
    names.reconcile(state.clock.now()).await
}

/// Passes until the process stops: one at once, then one every `EVERY` and one whenever something changes,
/// here or on another control plane, at least `settle` apart. Each says in the log what it changed, and which
/// names the publisher began refusing (once each, not every pass while it goes on).
///
/// From the moment it is called, before the passes are first polled, production's name follows production, so a
/// custom domain added from then on is told to point at it (decision 0064): a request served before the spawned task
/// first runs, which under load it may be, is told the same.
pub fn run<S: Stores, D: Dns>(
    state: AppState<S>,
    dns: D,
    private: bool,
    settle: Duration,
) -> impl std::future::Future<Output = ()> + Send {
    state.names_published.store(true, std::sync::atomic::Ordering::Relaxed);
    passes(state, dns, private, settle)
}

async fn passes<S: Stores, D: Dns>(state: AppState<S>, dns: D, private: bool, settle: Duration) {
    // Subscribed before the first pass reads anything, so a change made during it is heard.
    let mut changed = state.changes.subscribe_all();
    let mut refused_before = BTreeSet::new();
    loop {
        match publish_once(&state, &dns, private).await {
            Ok(pass) => {
                // Agents waiting for a value to be published are answered from this (`http::challenges`).
                state.challenges_published.send_replace(pass.challenges.published.clone());
                for change in &pass.challenges.changed {
                    let done = if change.adds { "published" } else { "taken down" };
                    eprintln!("names: a challenge's value at {} {done}", change.name);
                }
                for (change, why) in &pass.challenges.refused {
                    eprintln!("names: a challenge's value at {} is not published: {why}", change.name);
                }
                for change in pass.changed {
                    let at: Vec<String> = change.addresses.iter().map(ToString::to_string).collect();
                    match at.is_empty() {
                        true => eprintln!("names: {} removed", change.name),
                        false => eprintln!("names: {} → {}", change.name, at.join(", ")),
                    }
                }
                for (change, why) in &pass.refused {
                    if !refused_before.contains(&change.name) {
                        eprintln!("names: {} is not published: {why}", change.name);
                    }
                }
                refused_before = pass.refused.into_iter().map(|(change, _)| change.name).collect();
            }
            Err(error) => eprintln!("names: {error}"),
        }
        if state.changes.closing() {
            return;
        }
        // Changes heard meanwhile are still waiting below.
        tokio::time::sleep(settle).await;
        tokio::select! {
            () = tokio::time::sleep(EVERY) => {}
            _ = changed.changed() => {}
        }
    }
}
