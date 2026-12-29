//! What an agent's call says of its server, as the server store keeps it.

use weft_contracts::AgentHello;
use weft_domain::{AgentReport, Arch};

/// The most of why the team's bucket does not answer a server that is kept: enough to read, never enough to fill the
/// store (decision 0169).
const LONGEST_REASON: usize = 300;

/// The report a server's record is updated from: every word its agent said of the server on this call. An agent that
/// does not say its version is "unknown".
pub(crate) fn report(hello: &AgentHello) -> AgentReport {
    AgentReport {
        bucket_away: hello.bucket_away.as_ref().map(|why| why.chars().take(LONGEST_REASON).collect()),
        cpus: hello.cpus,
        // A kind no release of Weft is built for is as good as not said: it refuses nothing.
        arch: hello.arch.as_deref().and_then(Arch::parse),
        // As a router reads the address a connection comes from: an IPv4 one said as IPv6 is no other address.
        address: hello.address.map(|address| address.to_canonical()),
        // One that does not say what it runs is never told to take a release: nothing may wait for it to.
        updates_itself: hello.updates_itself && hello.version.is_some(),
        router_down: hello.router_down,
        edge_ready: hello.edge_ready,
        edge_address: hello.edge_address.map(|address| address.to_canonical()),
        builds_ahead: hello.builds_ahead,
        takes_spreads: hello.spreads,
        takes_memory: hello.takes_memory,
        runs_services: hello.runs_services,
        plain_processes: hello.plain_processes,
        router_key: hello.router_key.as_deref().filter(|key| is_key(key)).map(str::to_owned),
        router_version: hello.router_version.clone().map(String::from),
        ..AgentReport::new(hello.version.as_deref().unwrap_or("unknown"), hello.memory_mb)
    }
}

/// Whether `key` is a public key as every router says its own (`ed25519:` and 64 hexadecimal digits): another server's
/// router is told it, so nothing else goes by that name.
fn is_key(key: &str) -> bool {
    let hex = |digits: &str| digits.len() == 64 && digits.bytes().all(|b| b.is_ascii_hexdigit());
    key.strip_prefix("ed25519:").is_some_and(hex)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_every_word_its_agent_said_of_the_server() {
        let key = format!("ed25519:{}", "0f".repeat(32));
        let hello: AgentHello = serde_json::from_value(serde_json::json!({
            "server": "srv_a", "version": "0.3.0", "memory_mb": 2048, "cpus": 4, "arch": "aarch64", "address": "203.0.113.7",
            "updates_itself": true, "router_down": true, "edge_ready": true, "builds_ahead": true,
            "edge_address": "95.217.0.50",
            "plain_processes": true, "router_key": key, "spreads": true, "takes_memory": true,
            "runs_services": true,
            "router_version": "0.2.9",
        }))
        .unwrap();
        let report = report(&hello);
        assert_eq!(
            (report.agent_version.as_str(), report.memory_mb, report.cpus),
            ("0.3.0", Some(2048), Some(4))
        );
        assert_eq!(report.arch, Some(Arch::Aarch64));
        assert_eq!(report.address, Some("203.0.113.7".parse().unwrap()));
        assert!(report.updates_itself && report.router_down && report.edge_ready && report.builds_ahead);
        assert_eq!(report.edge_address, Some("95.217.0.50".parse().unwrap()));
        assert!(report.plain_processes, "it runs apps as plain processes");
        assert!(report.takes_spreads, "it runs a production as a spread");
        assert!(report.takes_memory, "it holds each app to the memory it is told");
        assert!(report.runs_services, "it runs marketplace services");
        assert_eq!(report.router_key, Some(key));
        assert_eq!(report.router_version.as_deref(), Some("0.2.9"), "its router did not move with it");
    }

    #[test]
    fn a_kind_of_processor_it_does_not_know_is_taken_as_not_said() {
        for (said, kept) in
            [("x86_64", Some(Arch::X86_64)), ("riscv64", None), ("", None), ("x86_64, or so", None)]
        {
            let hello: AgentHello =
                serde_json::from_value(serde_json::json!({ "server": "srv_a", "arch": said })).unwrap();
            assert_eq!(report(&hello).arch, kept, "{said}");
        }
    }

    #[test]
    fn keeps_a_routers_key_only_where_it_is_one() {
        let long = format!("ed25519:{}", "0f".repeat(33));
        for said in ["ed25519:0f0e", "ssh-ed25519 AAAA", long.as_str(), &"0f".repeat(32), ""] {
            let hello: AgentHello =
                serde_json::from_value(serde_json::json!({ "server": "srv_a", "router_key": said })).unwrap();
            assert_eq!(report(&hello).router_key, None, "{said}");
        }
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
