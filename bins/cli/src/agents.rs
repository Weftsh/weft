//! `weft agents` (decision 0069): where the rollout of the control plane's release to every server's agent
//! stands, and its kill switch. The operator's alone: the control plane refuses any other token.

use weft_contracts::{ApiError, RolloutView, TookView};
use weft_domain::ServerReach;

use crate::Done;
use crate::args::AgentsCommand;
use crate::client::Client;

pub(crate) fn execute(client: &Client, command: AgentsCommand) -> Result<Done, ApiError> {
    match command {
        AgentsCommand::Rollout => client.get("/v1/agents/rollout").map(|view| Done::Rollout(view, now())),
        AgentsCommand::Halt => client
            .post("/v1/agents/rollout/halt", &serde_json::json!({}))
            .map(|view| Done::Rollout(view, now())),
    }
}

fn now() -> u64 {
    crate::now_millis() / 1000
}

/// The rollout in words: its stage or why it halted, what holds it, each server told to take the release, and the
/// servers to install again. `now` is in seconds since the epoch.
pub(crate) fn text(view: &RolloutView, now: u64) -> String {
    let mut lines = vec![headline(view)];
    if let Some(waiting) = view.waiting.as_deref().filter(|_| !view.halted) {
        lines.push(format!("Waiting: {waiting}."));
    }
    if !view.halted && !view.held_back.is_empty() {
        lines.push(format!(
            "Held back from {}: a server of theirs that took it was unhealthy, so none of theirs takes it and those \
             that did go back.",
            view.held_back.join(", ")
        ));
    }
    if !view.took.is_empty() {
        lines.push(String::new());
        let rows: Vec<Vec<String>> = view.took.iter().map(|t| took(t, &view.release, now)).collect();
        lines.push(crate::tables::columns(&["SERVER", "FROM", "TOLD", "HEALTH"], &rows));
    }
    if !view.cannot_update.is_empty() {
        lines.push(String::new());
        lines.push(format!(
            "{} server(s) cannot update themselves to {}. {}.",
            view.cannot_update.len(),
            view.release,
            ServerReach::newest_agent_either_way("<server>")
        ));
        let rows: Vec<Vec<String>> = view
            .cannot_update
            .iter()
            .map(|s| vec![s.server.clone(), s.team.clone(), s.version.clone()])
            .collect();
        lines.push(crate::tables::columns(&["SERVER", "TEAM", "AGENT"], &rows));
    }
    if !view.routers_apart.is_empty() {
        lines.push(String::new());
        lines.push(format!(
            "{} server(s) serve by another release than their agent runs, as their router did not move with it. Its log \
             there says why (`journalctl -u weft-router`); `systemctl restart weft-router` moves it, and cuts off \
             whoever it is serving.",
            view.routers_apart.len(),
        ));
        let rows: Vec<Vec<String>> = view
            .routers_apart
            .iter()
            .map(|s| vec![s.server.clone(), s.team.clone(), s.agent.clone(), s.router.clone()])
            .collect();
        lines.push(crate::tables::columns(&["SERVER", "TEAM", "AGENT", "ROUTER"], &rows));
    }
    lines.join("\n")
}

fn headline(view: &RolloutView) -> String {
    let release = &view.release;
    if view.halted {
        let why = view.halted_because.as_deref().unwrap_or("halted");
        return format!(
            "{release} is halted ({why}). No server takes it from now on, and those that did go back to the \
             version they ran before.\nTo start it again, have the control plane name the release before \
             (`WEFT_RELEASE_VERSION`), then {release} once a server has called in. Restarting it alone does not."
        );
    }
    let Some(stage) = view.stage.as_deref() else {
        return match view.moving {
            0 => format!("Every server that calls in runs {release}, or cannot update itself."),
            n => format!(
                "No server has moved to {release} yet: {n} will, the canary first, as they claim work."
            ),
        };
    };
    let healthy = view.took.iter().filter(|t| t.health.as_deref() == Some("healthy")).count();
    let reach = match stage {
        "canary" => "the canary (1% of servers, at least one)",
        "early" => "the early stage (10% of servers, at least one)",
        _ => "every server",
    };
    format!("{release} reaches {reach}: {healthy} of {} server(s) run it.", view.moving)
}

fn took(t: &TookView, release: &str, now: u64) -> Vec<String> {
    let health = match (t.health.as_deref(), t.detail.as_deref()) {
        (Some(h), Some(detail)) => format!("{h}: {detail}"),
        (Some(h), None) => h.to_owned(),
        (None, _) => format!("not on {release} yet"),
    };
    vec![t.server.clone(), t.previous.clone(), ago(now.saturating_sub(t.at)), health]
}

/// How long ago, shortly: `4s ago`, `3m ago`.
pub(crate) fn ago(seconds: u64) -> String {
    match seconds {
        0..=59 => format!("{seconds}s ago"),
        60..=3599 => format!("{}m ago", seconds / 60),
        3600..=86_399 => format!("{}h ago", seconds / 3600),
        _ => format!("{}d ago", seconds / 86_400),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn halted(why: &str) -> RolloutView {
        serde_json::from_value(serde_json::json!({
            "release": "1.4.0", "stage": "canary", "halted": true, "halted_because": why, "started_at": 0,
            "moving": 1, "took": [], "cannot_update": [],
        }))
        .unwrap()
    }

    /// The operator sees every team's servers, and the rollout does not say how each is reached.
    #[test]
    fn says_for_each_kind_of_server_what_moves_one_that_cannot_update_itself() {
        let view = serde_json::from_value(serde_json::json!({
            "release": "1.4.0", "stage": "canary", "halted": false, "started_at": 0, "moving": 0, "took": [],
            "cannot_update": [{"server": "srv_1", "team": "acme", "version": "1.3.0"}],
        }));
        let said = text(&view.unwrap(), 0);
        let at = |words: &str| said.find(words).unwrap_or_else(|| panic!("no {words:?} in: {said}"));
        assert!(at("connected over SSH") < at("`weft servers install <server>`"), "{said}");
        assert!(at("`weft servers install <server>`") < at("Weft made in a cloud account"), "{said}");
        assert!(at("Weft made in a cloud account") < at("`weft servers destroy <server>`"), "{said}");
    }

    /// Restarting a control plane that names it changes nothing, which is what an operator would try first.
    #[test]
    fn says_how_a_halted_release_is_started_again() {
        let said = text(&halted("halted with `weft agents halt`"), 0);
        assert!(
            said.starts_with("1.4.0 is halted (halted with `weft agents halt`). No server takes it"),
            "{said}"
        );
        let again = "have the control plane name the release before (`WEFT_RELEASE_VERSION`), then 1.4.0 once a server \
                     has called in";
        assert!(said.contains(again), "{said}");
        assert!(said.contains("Restarting it alone does not"), "{said}");
    }
}
