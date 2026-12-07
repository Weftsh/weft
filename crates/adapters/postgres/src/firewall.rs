//! Each project's firewall (decision 0056), kept in three columns of `projects`, and changed one change at a
//! time under the project's row lock, so two changes at once both take effect and the rule limit holds.

use weft_domain::{Firewall, FirewallChange, IpAction, IpNet, IpRule, ProjectId, RateLimit};
use weft_ports::{FirewallChanged, ProjectStoreError};

use crate::{PgStores, corrupt};

/// The word kept among the rules while Cloudflare is in front of the project's custom domains (decision 0102).
const CLOUDFLARE: &str = "cloudflare";

/// The firewall as kept: its rules, `block=<range>` or `allow=<range>` separated by spaces, with `cloudflare`
/// after them while Cloudflare is in front; and its limit.
pub(crate) fn read(rules: &str, requests: Option<i32>, seconds: Option<i32>) -> Result<Firewall, String> {
    let cloudflare = rules.split_whitespace().any(|word| word == CLOUDFLARE);
    let rules = rules
        .split_whitespace()
        .filter(|word| *word != CLOUDFLARE)
        .map(|rule| {
            let (action, net) = rule.split_once('=').ok_or_else(|| format!("`{rule}` is not a rule"))?;
            let action =
                IpAction::parse(action).ok_or_else(|| format!("`{action}` is not block or allow"))?;
            Ok(IpRule { net: IpNet::parse(net).map_err(|e| e.to_string())?, action })
        })
        .collect::<Result<_, String>>()?;
    let rate_limit = match (requests, seconds) {
        (Some(requests), Some(seconds)) => {
            let requests = u32::try_from(requests).map_err(|e| e.to_string())?;
            let seconds = u64::try_from(seconds).map_err(|e| e.to_string())?;
            Some(RateLimit::new(requests, seconds).map_err(|e| e.to_string())?)
        }
        _ => None,
    };
    Ok(Firewall { rules, rate_limit, cloudflare })
}

/// The firewall's rules as kept.
pub(crate) fn rules(firewall: &Firewall) -> String {
    let mut rules: Vec<String> =
        firewall.rules.iter().map(|r| format!("{}={}", r.action.as_str(), r.net)).collect();
    if firewall.cloudflare {
        rules.push(CLOUDFLARE.to_owned());
    }
    rules.join(" ")
}

/// The firewall's limit as kept: requests, then seconds; both within `integer` by the domain's bounds.
pub(crate) fn limit(firewall: &Firewall) -> (Option<i32>, Option<i32>) {
    let Some(limit) = firewall.rate_limit else { return (None, None) };
    let requests = i32::try_from(limit.requests()).unwrap_or(i32::MAX);
    (Some(requests), Some(i32::try_from(limit.per_seconds()).unwrap_or(i32::MAX)))
}

fn unavailable(error: impl std::fmt::Display) -> ProjectStoreError {
    ProjectStoreError::Unavailable(error.to_string())
}

/// Reads the project's firewall under its row lock, makes the change, and writes it back if it changed.
pub(crate) async fn change(
    stores: &PgStores,
    project: &ProjectId,
    change: FirewallChange,
) -> Result<FirewallChanged, ProjectStoreError> {
    let mut tx = stores.pool.begin().await.map_err(unavailable)?;
    let row: Option<(String, Option<i32>, Option<i32>)> = sqlx::query_as(
        "SELECT firewall_rules, rate_limit_requests, rate_limit_seconds FROM projects WHERE id = $1 FOR UPDATE",
    )
    .bind(project.as_str())
    .fetch_optional(&mut *tx)
    .await
    .map_err(unavailable)?;
    let Some((kept, requests, seconds)) = row else { return Ok(FirewallChanged::NoProject) };
    let mut firewall =
        read(&kept, requests, seconds).map_err(|e| ProjectStoreError::Unavailable(corrupt("projects", e)))?;
    let changed = match firewall.apply(change) {
        Ok(changed) => changed,
        // Dropping the transaction rolls it back: nothing was written.
        Err(refused) => return Ok(FirewallChanged::Refused(refused)),
    };
    if changed {
        let (requests, seconds) = limit(&firewall);
        sqlx::query(
            "UPDATE projects SET firewall_rules = $2, rate_limit_requests = $3, rate_limit_seconds = $4 \
             WHERE id = $1",
        )
        .bind(project.as_str())
        .bind(rules(&firewall))
        .bind(requests)
        .bind(seconds)
        .execute(&mut *tx)
        .await
        .map_err(unavailable)?;
    }
    tx.commit().await.map_err(unavailable)?;
    Ok(FirewallChanged::Made { firewall, changed })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_back_what_it_keeps_and_refuses_what_it_could_not_have_written() {
        let mut firewall = Firewall::default();
        firewall.set(IpNet::parse("2001:db8::/32").unwrap(), IpAction::Allow).unwrap();
        firewall.set(IpNet::parse("203.0.113.7").unwrap(), IpAction::Block).unwrap();
        firewall.rate_limit = RateLimit::new(3, 60).ok();
        let (requests, seconds) = limit(&firewall);
        assert_eq!(rules(&firewall), "allow=2001:db8::/32 block=203.0.113.7");
        assert_eq!(read(&rules(&firewall), requests, seconds), Ok(firewall));
        assert!(read("deny=1.2.3.4", None, None).is_err());
        assert!(read("block=shop", None, None).is_err());
        assert!(read("", Some(0), Some(60)).is_err());
    }

    #[test]
    fn keeps_cloudflare_in_front_beside_the_rules() {
        let mut firewall = Firewall { cloudflare: true, ..Firewall::default() };
        assert_eq!(rules(&firewall), "cloudflare");
        assert_eq!(read("cloudflare", None, None), Ok(firewall.clone()));
        firewall.set(IpNet::parse("203.0.113.7").unwrap(), IpAction::Block).unwrap();
        assert_eq!(rules(&firewall), "block=203.0.113.7 cloudflare");
        assert_eq!(read(&rules(&firewall), None, None), Ok(firewall));
    }
}
