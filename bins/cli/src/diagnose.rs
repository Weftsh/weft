//! `weft servers diagnose` (decision 0081): what Weft knows of a server, in words to read; `--json` prints the bundle
//! itself, to save and send to support.

use weft_contracts::{AgentHealth, ServerDiagnosis, TlsHostStatus};

use crate::agents::ago;

pub(crate) fn text(d: &ServerDiagnosis) -> String {
    let s = &d.server;
    let mut lines = vec![format!("{}: {}", s.id, s.status)];
    lines.push(match &d.agent {
        Some(agent) => agent_line(agent),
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
        lines.push(format!("{} of {memory} MB set aside for its apps.", s.reserved_mb));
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

fn agent_line(agent: &AgentHealth) -> String {
    let release = match (agent.version == agent.release, agent.updates_itself) {
        (true, _) => String::new(),
        (false, true) => format!(" (the release is {}, which it can take itself)", agent.release),
        (false, false) => {
            format!(
                " (the release is {}; it cannot take it itself, so install Weft on it again)",
                agent.release
            )
        }
    };
    format!("Its agent runs {}{release}, and last called {}.", agent.version, ago(agent.quiet_seconds))
}

/// Each host's TLS/ACME standing the router last said (decision 0210).
fn tls_lines(tls: &[TlsHostStatus]) -> Vec<String> {
    if tls.is_empty() {
        return Vec::new();
    }
    let mut lines = vec!["TLS/ACME by host:".to_owned()];
    for host in tls {
        lines.push(match host.state.as_str() {
            "active" => match host.not_after {
                Some(ms) => format!("  {}: active (certificate until {ms})", host.host),
                None => format!("  {}: active", host.host),
            },
            "waiting_dns" => format!(
                "  {}: waiting on DNS{}",
                host.host,
                host.detail.as_ref().map(|d| format!(" — {d}")).unwrap_or_default()
            ),
            "refused" => format!(
                "  {}: refused{}",
                host.host,
                host.detail.as_ref().map(|d| format!(" — {d}")).unwrap_or_default()
            ),
            other => format!("  {}: {other}", host.host),
        });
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
    use super::{said_order, spoken};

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
