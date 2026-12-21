//! Enrich domain status with the router's concrete TLS/ACME standing (decision 0210): a waiting_dns or refused
//! detail from a fresh server word beats a generic certificate-probe reason when both exist. A live domain keeps
//! its status; a host another fresh word reports as `active` is not overwritten by a stale wait or refusal.

use weft_contracts::DomainView;
use weft_domain::{Project, ServerApps};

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
    let problems = problems_for(&words);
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

fn problems_for(words: &[ServerApps]) -> std::collections::BTreeMap<String, String> {
    let active: std::collections::HashSet<&str> = words
        .iter()
        .flat_map(|word| word.tls.iter())
        .filter(|host| host.state == "active")
        .map(|host| host.host.as_str())
        .collect();
    let mut problems = std::collections::BTreeMap::new();
    for word in words {
        for host in &word.tls {
            if active.contains(host.host.as_str()) {
                continue;
            }
            if let Some(detail) = host.problem() {
                problems.entry(host.host.clone()).or_insert_with(|| detail.to_owned());
            }
        }
    }
    problems
}

#[cfg(test)]
#[path = "domains_tls_tests.rs"]
mod tests;
