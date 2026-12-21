//! Enrich domain status with the router's concrete TLS/ACME standing (decision 0210): a waiting_dns or refused
//! detail from a fresh server word beats a generic certificate-probe reason when both exist. A live domain keeps
//! its status; a host a certificate in force serves on another server is not overwritten by a wait or refusal.

use weft_contracts::DomainView;
use weft_domain::{HostTls, Project, ServerApps, Timestamp};

use super::super::app_states;
use super::super::failure::Failure;
use crate::state::{AppState, Stores};

/// Prefer a router's ACME/DNS-mismatch detail for each domain when a fresh word names that host.
pub(super) async fn enrich_tls<S: Stores>(
    state: &AppState<S>,
    project: &Project,
    mut domains: Vec<DomainView>,
) -> Result<Vec<DomainView>, Failure> {
    if domains.is_empty() {
        return Ok(domains);
    }
    let words = app_states::fresh(state, &project.team).await?;
    let problems = problems_for(&words, state.clock.now());
    if problems.is_empty() {
        return Ok(domains);
    }
    apply_problems(&mut domains, &problems);
    Ok(domains)
}

fn apply_problems(domains: &mut [DomainView], problems: &std::collections::BTreeMap<String, String>) {
    for view in domains {
        if view.status.as_deref() == Some("live") {
            continue;
        }
        let host = view.domain.as_str();
        let Some(detail) = problems.get(host) else { continue };
        view.status_detail = Some(detail.clone());
    }
}

fn problems_for(words: &[ServerApps], now: Timestamp) -> std::collections::BTreeMap<String, String> {
    let active: std::collections::HashSet<&str> = words
        .iter()
        .flat_map(|word| word.tls.iter())
        .filter(|host| host.serves(now))
        .map(HostTls::host)
        .collect();
    let mut problems = std::collections::BTreeMap::new();
    for word in words {
        for host in word.tls.iter().filter(|host| !active.contains(host.host())) {
            let why = match (host.trouble(), host.until()) {
                (Some(trouble), _) => trouble.detail.clone(),
                (None, Some(until)) => {
                    format!("{}: its certificate ran out on {}", host.host(), until.iso8601())
                }
                (None, None) => continue,
            };
            problems.entry(host.host().to_owned()).or_insert(why);
        }
    }
    problems
}

#[cfg(test)]
#[path = "domains_tls_tests.rs"]
mod tests;
