//! `weft servers diagnose` (decision 0081): what Weft knows of a server, in words to read; `--json` prints the bundle
//! itself, to save and send to support.

use weft_contracts::{AgentHealth, ServerDiagnosis, SshGuardView, TlsHostStatus};
use weft_domain::{ServerReach, Timestamp};

use crate::agents::ago;

pub(crate) fn text(d: &ServerDiagnosis) -> String {
    let s = &d.server;
    let mut lines = vec![format!("{}: {}", s.id, s.status)];
    lines.push(match &d.agent {
        Some(agent) => agent_line(agent, &s.id, ServerReach::of(s.host.is_some())),
        None => "Its agent has never called.".to_owned(),
    });
    if d.agent.as_ref().is_some_and(|agent| agent.plain_processes) {
        lines.push(
            "It runs apps as plain processes, so its apps cannot reach a private network (`journalctl -u \
             weft-agent` says why)."
                .to_owned(),
        );
    }
    if let Some(took) = d.agent.as_ref().and_then(|a| a.took.as_ref().map(|t| (a, t))) {
        let (agent, t) = took;
        let health = match (&t.health, &t.detail) {
            (Some(h), Some(detail)) => format!("{h}: {detail}"),
            (Some(h), None) => h.clone(),
            (None, _) => "not heard from on it yet".to_owned(),
        };
        lines.push(format!("It took {} in place of {}: {health}.", agent.release, t.previous));
    }
    if !s.labels.is_empty() {
        lines.push(format!("Takes {}.", spoken(&said_order(&s.labels))));
    }
    if let Some(memory) = s.memory_mb {
        lines.push(format!("{} of {memory} MB set aside.", s.reserved_mb));
    }
    if let Some(disk) = s.hygiene.as_ref().and_then(|hygiene| hygiene.disk) {
        lines.push(format!("Its disk is {} full.", disk.space_used_percent));
    }
    lines.push(match d.apps.as_slice() {
        [] => "Runs no apps.".to_owned(),
        apps => {
            let apps: Vec<String> = apps.iter().map(|a| format!("{} ({} MB)", a.app, a.memory_mb)).collect();
            format!("Runs {}.", spoken(&apps))
        }
    });
    lines.extend(
        s.moving.iter().map(|m| format!("Moving {} from {} to {}: {}.", m.app, m.from, m.to, m.phase)),
    );
    lines.push(match &d.storage.bucket {
        Some(b) if b.prefix.is_empty() => {
            format!("Builds are kept in {} (the whole bucket) at {}.", b.bucket, b.endpoint)
        }
        Some(b) => format!("Builds are kept in {}/{}/ at {}.", b.bucket, b.prefix, b.endpoint),
        None => "Builds are kept on each server's own disk: the team has connected no bucket.".to_owned(),
    });
    if let Some(away) = &d.storage.unanswered {
        lines.push(format!(
            "The bucket stopped answering it {}: {}. Builds made there wait on its disk until it answers again.",
            ago(away.for_seconds),
            away.why
        ));
    }
    if let Some(hygiene) = &s.hygiene {
        lines.push(format!("Server Hygiene & Patch Status is {}: {}.", hygiene.standing, hygiene.summary));
        lines.extend(hygiene.ssh_guard.map(guessing));
    }
    lines.extend(tls_lines(&d.tls));
    if d.activity.is_empty() {
        lines.push("No recent activity names it.".to_owned());
    } else {
        lines.push("Recent activity that names it, newest first:".to_owned());
        lines.extend(d.activity.iter().map(|e| {
            let when = ago(d.made_at.saturating_sub(e.at) / 1000);
            let why = if e.why.is_empty() { String::new() } else { format!(": {}", e.why) };
            format!("  {when}  {}  {}{why}", e.by, e.what)
        }));
    }
    lines.push(format!(
        "For support, `weft --json servers diagnose {id} > {id}.json` saves all of it. Nothing in it is secret.",
        id = s.id
    ));
    lines.join("\n")
}

fn agent_line(agent: &AgentHealth, server: &str, reach: ServerReach) -> String {
    let (release, advice) = match (agent.version == agent.release, agent.updates_itself) {
        (true, _) => (String::new(), String::new()),
        (false, true) => {
            (format!(" (the release is {}, which it can take itself)", agent.release), String::new())
        }
        (false, false) => {
            let release = format!(" (the release is {}, which it cannot take itself)", agent.release);
            (release, format!(" To move it: {}.", reach.newest_agent(server)))
        }
    };
    let called = ago(agent.quiet_seconds);
    format!("Its agent runs {}{release}, and last called {called}.{advice}", agent.version)
}

/// Only what Weft knows: another guard may run where its own is off, and the count is as old as the last report
/// (decision 0212).
fn guessing(guard: SshGuardView) -> String {
    match (guard.on, guard.blocked) {
        (false, _) => "Weft is not blocking SSH guessing.".to_owned(),
        (true, 1) => "SSH guessing is blocked: 1 address when it last reported.".to_owned(),
        (true, blocked) => format!("SSH guessing is blocked: {blocked} addresses when it last reported."),
    }
}

/// Each host's TLS/ACME standing the router last said (decision 0210).
fn tls_lines(tls: &[TlsHostStatus]) -> Vec<String> {
    if tls.is_empty() {
        return Vec::new();
    }
    let mut lines = vec!["TLS/ACME by host:".to_owned()];
    for host in tls {
        let until = host.not_after.map(|at| Timestamp::from_millis(at).to_the_minute());
        let why = host.detail.as_ref().map(|d| format!(" — {d}")).unwrap_or_default();
        let standing = match (host.state.as_str(), until) {
            ("active", Some(until)) => format!("active (certificate until {until}){why}"),
            ("expired", Some(until)) => format!("its certificate ran out on {until}{why}"),
            ("waiting_dns", _) => format!("waiting on DNS{why}"),
            (state, _) => format!("{state}{why}"),
        };
        lines.push(format!("  {}: {standing}", host.host));
    }
    lines
}

/// What a server takes in the order a person says it: prod, preview, build.
fn said_order(labels: &[String]) -> Vec<String> {
    let rank =
        |label: &String| ["prod", "preview", "build"].iter().position(|l| l == label).unwrap_or(usize::MAX);
    let mut labels = labels.to_vec();
    labels.sort_by_key(rank);
    labels
}

/// Joined as a person says a list: "a, b and c".
fn spoken(parts: &[String]) -> String {
    match parts {
        [] => String::new(),
        [one] => one.clone(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
    }
}

#[cfg(test)]
mod tests {
    use weft_contracts::{SshGuardView, TlsHostStatus};

    use super::{guessing, said_order, spoken, text, tls_lines};

    /// A server Weft made is reached over no SSH: `weft servers install` refuses it, so it is not named.
    #[test]
    fn says_what_gets_the_newest_agent_onto_a_server_by_how_it_is_reached() {
        let said = |host: Option<&str>| {
            let mut server = serde_json::json!({
                "id": "srv_1", "agent_version": "0.1.8", "status": "online", "first_seen": 0, "last_seen": 0,
            });
            if let Some(host) = host {
                server["host"] = host.into();
            }
            let bundle = serde_json::json!({
                "made_at": 0, "control_plane": "0.1.9", "server": server, "storage": {},
                "agent": {"version": "0.1.8", "release": "0.1.9", "updates_itself": false, "last_called": 0,
                          "quiet_seconds": 5},
            });
            let said = text(&serde_json::from_value(bundle).unwrap());
            said.lines().find(|line| line.starts_with("Its agent runs")).unwrap().to_owned()
        };
        let made = said(None);
        assert!(made.contains("`weft servers create <provider>`"), "{made}");
        assert!(made.contains("`weft servers drain srv_1` and `weft servers destroy srv_1`"), "{made}");
        assert!(!made.contains("install"), "{made}");
        let ssh = said(Some("203.0.113.10"));
        let (key, install) =
            (ssh.find("`weft servers rotate-key srv_1`"), ssh.find("`weft servers install srv_1`"));
        assert!(key.is_some() && key < install, "an install needs a key Weft may have given up: {ssh}");
        assert!(!ssh.contains("destroy"), "{ssh}");
    }

    #[test]
    fn says_how_many_addresses_are_blocked_as_a_person_counts() {
        let said = |on, blocked| guessing(SshGuardView { on, blocked });
        assert_eq!(said(true, 0), "SSH guessing is blocked: 0 addresses when it last reported.");
        assert_eq!(said(true, 1), "SSH guessing is blocked: 1 address when it last reported.");
        assert_eq!(said(true, 3), "SSH guessing is blocked: 3 addresses when it last reported.");
        assert_eq!(said(false, 0), "Weft is not blocking SSH guessing.");
    }

    #[test]
    fn says_when_a_certificate_runs_out_as_a_date_and_what_keeps_its_next_one() {
        let host = |state: &str, detail: Option<&str>, not_after| TlsHostStatus {
            host: "shop.example.com".to_owned(),
            state: state.to_owned(),
            detail: detail.map(str::to_owned),
            not_after,
            ..TlsHostStatus::default()
        };
        let said = |host: TlsHostStatus| tls_lines(&[host]).pop().unwrap();
        let until = Some(1_796_220_185_123);
        assert_eq!(
            said(host("active", None, until)),
            "  shop.example.com: active (certificate until 2026-12-02 14:04 UTC)"
        );
        assert_eq!(
            said(host("active", Some("rateLimited"), until)),
            "  shop.example.com: active (certificate until 2026-12-02 14:04 UTC) — rateLimited"
        );
        assert_eq!(
            said(host("expired", None, until)),
            "  shop.example.com: its certificate ran out on 2026-12-02 14:04 UTC"
        );
        assert_eq!(
            said(host("refused", Some("rateLimited"), until)),
            "  shop.example.com: refused — rateLimited"
        );
        assert_eq!(said(host("waiting_dns", None, None)), "  shop.example.com: waiting on DNS");
    }

    #[test]
    fn joins_a_list_as_a_person_says_it() {
        let words = |w: &[&str]| w.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>();
        assert_eq!(spoken(&words(&["prod"])), "prod");
        assert_eq!(spoken(&words(&["prod", "preview"])), "prod and preview");
        assert_eq!(spoken(&words(&["prod", "preview", "build"])), "prod, preview and build");
    }

    #[test]
    fn says_what_a_server_takes_in_the_order_people_say_it() {
        let words = |w: &[&str]| w.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>();
        assert_eq!(said_order(&words(&["build", "preview", "prod"])), words(&["prod", "preview", "build"]));
        assert_eq!(said_order(&words(&["build", "prod"])), words(&["prod", "build"]));
    }
}
