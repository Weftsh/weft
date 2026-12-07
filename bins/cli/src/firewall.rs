//! `weft firewall` (decision 0056): the addresses a project refuses or lets in alone, and how many requests
//! each address may send; and Cloudflare in front of its custom domains (decision 0102).

use weft_contracts::{ApiError, ChangeIpRule, FirewallView, SetCloudflare, SetRateLimit};
use weft_domain::IpNet;

use crate::Done;
use crate::args::FirewallCommand;
use crate::client::{Client, segment};

pub(crate) fn execute(client: &Client, command: FirewallCommand) -> Result<Done, ApiError> {
    let path = |project: &str, rest: &str| format!("/v1/projects/{}/firewall{rest}", segment(project));
    let change = |project: &str, rest: &str, range: &str, said: &str| {
        let view: FirewallView =
            client.post(&path(project, rest), &ChangeIpRule { range: range.to_owned() })?;
        // The range as it is kept (a range written with an address inside it is kept as its network).
        let kept = IpNet::parse(range).map_or_else(|_| range.to_owned(), |net| net.to_string());
        let said = said.replace("{range}", &kept).replace("{project}", &view.project);
        Ok(Done::Firewall(view, Some(said)))
    };
    match command {
        FirewallCommand::Show { project } => {
            client.get(&path(&project, "")).map(|view| Done::Firewall(view, None))
        }
        FirewallCommand::Block { project, range } => {
            change(&project, "/block", &range, "Blocked {range} from {project}.")
        }
        FirewallCommand::Allow { project, range } => change(
            &project,
            "/allow",
            &range,
            "Let {range} into {project}: every address no allow rule covers is refused.",
        ),
        FirewallCommand::Remove { project, range } => {
            change(&project, "/remove", &range, "{project} has no rule for {range} now.")
        }
        FirewallCommand::Limit { project, requests, per } => {
            let view: FirewallView =
                client.put(&path(&project, "/limit"), &SetRateLimit { requests, per })?;
            let said = view.rate_limit.map_or_else(
                || format!("{} has no rate limit now.", view.project),
                |limit| format!("Each address may send {} to {} now.", per_window(limit), view.project),
            );
            Ok(Done::Firewall(view, Some(said)))
        }
        FirewallCommand::Cloudflare { project, state } => {
            let view: FirewallView = client.put(&path(&project, "/cloudflare"), &SetCloudflare { state })?;
            let said = if view.cloudflare {
                format!(
                    "Cloudflare is in front of {}'s custom domains: they answer Cloudflare alone, and Cloudflare is \
                     believed about who each visitor is.",
                    view.project
                )
            } else {
                format!("{}'s custom domains answer every address again.", view.project)
            };
            Ok(Done::Firewall(view, Some(said)))
        }
    }
}

fn per_window(limit: weft_contracts::RateLimitView) -> String {
    let requests =
        if limit.requests == 1 { "1 request".to_owned() } else { format!("{} requests", limit.requests) };
    let seconds =
        if limit.per_seconds == 1 { "1 second".to_owned() } else { format!("{} seconds", limit.per_seconds) };
    format!("{requests} in {seconds}")
}

/// The firewall: each rule, what that leaves for every other address, and the limit; or what a change did.
pub(crate) fn shown(view: &FirewallView, said: Option<&str>) -> String {
    if let Some(said) = said {
        return format!("{said} Servers apply it within seconds.");
    }
    let mut lines = vec![format!("{}'s firewall:", view.project)];
    if view.rules.is_empty() {
        lines.push("  No rules: every address is let in.".to_owned());
    }
    lines.extend(view.rules.iter().map(|rule| format!("  {:<5}  {}", rule.action, rule.range)));
    if view.rules.iter().any(|rule| rule.action == "allow") {
        lines.push("  Every other address is refused.".to_owned());
    }
    lines.push(match view.rate_limit {
        Some(limit) => format!("  Each address may send {}.", per_window(limit)),
        None => "  No rate limit.".to_owned(),
    });
    if view.cloudflare {
        lines
            .push("  Cloudflare is in front of its custom domains: they answer Cloudflare alone.".to_owned());
    }
    lines.join("\n")
}

#[cfg(test)]
mod tests {
    use weft_contracts::{IpRuleView, RateLimitView};

    use super::*;

    #[test]
    fn says_what_the_firewall_leaves_for_every_other_address() {
        let rule =
            |action: &str, range: &str| IpRuleView { action: action.to_owned(), range: range.to_owned() };
        let mut view = FirewallView {
            project: "shop".to_owned(),
            rules: Vec::new(),
            rate_limit: None,
            cloudflare: false,
        };
        assert_eq!(
            shown(&view, None),
            "shop's firewall:\n  No rules: every address is let in.\n  No rate limit."
        );
        view.rules = vec![rule("block", "203.0.113.7"), rule("allow", "198.51.100.0/24")];
        view.rate_limit = Some(RateLimitView { requests: 1, per_seconds: 1 });
        assert_eq!(
            shown(&view, None),
            "shop's firewall:\n  block  203.0.113.7\n  allow  198.51.100.0/24\n  \
             Every other address is refused.\n  Each address may send 1 request in 1 second."
        );
        view.cloudflare = true;
        assert!(
            shown(&view, None)
                .ends_with("\n  Cloudflare is in front of its custom domains: they answer Cloudflare alone.")
        );
    }
}
