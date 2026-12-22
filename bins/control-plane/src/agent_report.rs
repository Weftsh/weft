//! What an agent's call says of its server, as the server store keeps it.

use weft_contracts::AgentHello;
use weft_domain::AgentReport;

/// The most of why the team's bucket does not answer a server that is kept: enough to read, never enough to fill the
/// store (decision 0169).
const LONGEST_REASON: usize = 300;

/// The report a server's record is updated from: every word its agent said of the server on this call. An agent that
/// does not say its version is "unknown".
pub(crate) fn report(hello: &AgentHello) -> AgentReport {
    AgentReport {
        bucket_away: hello.bucket_away.as_ref().map(|why| why.chars().take(LONGEST_REASON).collect()),
        cpus: hello.cpus,
        address: hello.address,
        updates_itself: hello.updates_itself,
        router_down: hello.router_down,
        edge_ready: hello.edge_ready,
        builds_ahead: hello.builds_ahead,
        takes_spreads: hello.spreads,
        plain_processes: hello.plain_processes,
        router_key: hello.router_key.clone(),
        router_version: hello.router_version.clone().map(String::from),
        ..AgentReport::new(hello.version.as_deref().unwrap_or("unknown"), hello.memory_mb)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_every_word_its_agent_said_of_the_server() {
        let hello: AgentHello = serde_json::from_value(serde_json::json!({
            "server": "srv_a", "version": "0.3.0", "memory_mb": 2048, "cpus": 4, "address": "203.0.113.7",
            "updates_itself": true, "router_down": true, "edge_ready": true, "builds_ahead": true,
            "plain_processes": true, "router_key": "ed25519:0f0e", "spreads": true, "router_version": "0.2.9",
        }))
        .unwrap();
        let report = report(&hello);
        assert_eq!(
            (report.agent_version.as_str(), report.memory_mb, report.cpus),
            ("0.3.0", Some(2048), Some(4))
        );
        assert_eq!(report.address, Some("203.0.113.7".parse().unwrap()));
        assert!(report.updates_itself && report.router_down && report.edge_ready && report.builds_ahead);
        assert!(report.plain_processes, "it runs apps as plain processes");
        assert!(report.takes_spreads, "it runs a production as a spread");
        assert_eq!(report.router_key.as_deref(), Some("ed25519:0f0e"));
        assert_eq!(report.router_version.as_deref(), Some("0.2.9"), "its router did not move with it");
    }

    #[test]
    fn keeps_why_the_bucket_does_not_answer_cut_to_what_is_read() {
        let said = "the store refused to write: the credentials lack that permission";
        let hello: AgentHello =
            serde_json::from_value(serde_json::json!({ "server": "srv_a", "bucket_away": said })).unwrap();
        assert_eq!(report(&hello).bucket_away.as_deref(), Some(said));
        let long = "é".repeat(LONGEST_REASON * 4);
        let hello: AgentHello =
            serde_json::from_value(serde_json::json!({ "server": "srv_a", "bucket_away": long })).unwrap();
        let kept = report(&hello).bucket_away.unwrap();
        assert_eq!(
            kept.chars().count(),
            LONGEST_REASON,
            "a word of any length is cut, on a character's edge"
        );
    }

    #[test]
    fn an_agent_that_says_nothing_is_an_unknown_version_that_says_nothing() {
        let hello: AgentHello = serde_json::from_value(serde_json::json!({ "server": "srv_a" })).unwrap();
        assert_eq!(report(&hello), AgentReport::new("unknown", None));
    }
}
