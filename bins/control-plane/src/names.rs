//! Weft's names in DNS (decision 0050): the zone brought to where apps run every half minute and as soon as
//! anything changes, on every control plane, with no lock between them (`specs/tla/Names.tla`).

use std::collections::BTreeSet;
use std::time::Duration;

use weft_application::{Names, NamesError, Pass};
use weft_domain::OurDomains;
use weft_ports::{Allowance, Clock, Dns, DnsError};

pub use crate::names_settings::{
    CLOUDFLARE_SETTLE, DIGITALOCEAN_SETTLE, Publisher, ROUTE53_SETTLE, Settings,
};
use crate::state::{AppState, Stores};

/// How often the zone is brought up to date when nothing announces a change: what a server going quiet, which
/// nothing announces, waits for at most.
pub const EVERY: Duration = Duration::from_secs(30);

/// The longest a provider that takes no more calls is left alone when it does not say for how long: a name taken down
/// goes within about a minute of its calls coming back.
const AGAIN: Duration = Duration::from_secs(60);

/// The longest it is left alone however long it says: Cloudflare's five minutes. One call each time costs nothing.
const LONGEST: Duration = Duration::from_secs(5 * 60);

/// Weft's names, as `state` keeps where apps run and `dns` publishes them.
fn names<'a, S: Stores, D: Dns>(
    state: &'a AppState<S>,
    dns: &'a D,
    private: bool,
) -> Names<'a, S::Projects, S::Deployments, S::Servers, D, S::Abuse> {
    Names {
        projects: &*state.projects,
        deployments: &*state.deployments,
        servers: &*state.servers,
        dns,
        abuse: &*state.reports,
        domains: OurDomains { platform: &state.domains.platform, previews: &state.domains.previews },
        private,
    }
}

/// One pass: what it changed in `dns`, or why it could not finish.
pub async fn publish_once<S: Stores, D: Dns>(
    state: &AppState<S>,
    dns: &D,
    private: bool,
) -> Result<Pass, NamesError> {
    names(state, dns, private).reconcile(state.clock.now()).await
}

/// Passes until the process stops: one at once, then one every `EVERY` and one whenever something changes that would
/// move a name, here or on another control plane, at least `settle` apart, and further apart as `Pace` says. Each says
/// in the log what it changed, and which names the publisher began refusing (once each, not every pass while it goes on).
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
    let mut pace = Pace::new(settle, D::ALLOWANCE);
    loop {
        let pass = publish_once(&state, &dns, private).await;
        let wait = pace.after(&pass);
        let last = match pass {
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
                for change in &pass.changed {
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
                refused_before = pass.refused.iter().map(|(change, _)| change.name.clone()).collect();
                Some(pass)
            }
            Err(error @ NamesError::Dns(DnsError::Limited { .. })) => {
                eprintln!("names: {error}; asked again in {} s", wait.as_secs());
                None
            }
            Err(error) => {
                eprintln!("names: {error}");
                None
            }
        };
        if state.changes.closing() {
            return;
        }
        // Changes heard meanwhile are still waiting below.
        tokio::time::sleep(wait).await;
        let next = tokio::time::Instant::now() + EVERY;
        loop {
            tokio::select! {
                () = tokio::time::sleep_until(next) => break,
                _ = changed.changed() => {}
            }
            // A provider is asked for all it holds only when the change would move something there: most move nothing.
            let Some(last) = last.as_ref().filter(|_| D::ALLOWANCE.is_some()) else { break };
            let settled = names(&state, &dns, private).settled(last, state.clock.now()).await;
            if state.changes.closing() || !settled.unwrap_or(false) {
                break;
            }
            tokio::time::sleep(settle).await;
        }
    }
}

/// How long a pass leaves before the next, so that a publisher's provider goes on taking its calls.
struct Pace {
    least: Duration,
    allowance: Option<Allowance>,
    /// What the last listing took, which the next will take again.
    calls: u32,
    /// How many passes in a row were refused for how many calls were made.
    refused: u32,
}

impl Pace {
    fn new(least: Duration, allowance: Option<Allowance>) -> Self {
        Self { least, allowance, calls: 0, refused: 0 }
    }

    /// `least`; or longer as the zone grows, so that passes one after another take half the provider's allowance at
    /// most; or, once it takes no more, as long as it says, and twice as long each time when it does not.
    fn after(&mut self, pass: &Result<Pass, NamesError>) -> Duration {
        let mut wait = Duration::ZERO;
        match pass {
            Ok(pass) => (self.calls, self.refused) = (pass.calls, 0),
            Err(NamesError::Dns(DnsError::Limited { wait: told, .. })) => {
                let doubled = Duration::from_secs(5) * 2_u32.saturating_pow(self.refused.min(8));
                self.refused = self.refused.saturating_add(1);
                wait = told.unwrap_or(doubled.min(AGAIN)).min(LONGEST);
            }
            Err(_) => {}
        }
        let listing = self.allowance.map_or(Duration::ZERO, |allowance| allowance.between(self.calls));
        wait.max(listing).max(self.least)
    }
}

#[cfg(test)]
#[path = "names_tests.rs"]
mod tests;
