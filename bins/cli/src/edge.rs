//! `weft edge` (decision 0086): one permanent address for every app of the team in a connected cloud account,
//! starting with one online production server and adding automatic failover standby once a second joins.

use weft_contracts::{ApiError, EdgeShown, EdgeView, EnableEdge};
use weft_domain::Timestamp;

use crate::Done;
use crate::args::EdgeCommand;
use crate::client::Client;

/// What `weft edge` did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum EdgeDone {
    Shown(EdgeShown),
    On(EdgeView),
    Off(EdgeView),
}

pub(crate) fn execute(client: &Client, command: Option<EdgeCommand>) -> Result<Done, ApiError> {
    let done = match command {
        None => EdgeDone::Shown(client.get("/v1/edge")?),
        Some(EdgeCommand::Enable { cloud }) => EdgeDone::On(client.post("/v1/edge", &EnableEdge { cloud })?),
        Some(EdgeCommand::Disable) => EdgeDone::Off(client.delete("/v1/edge")?),
    };
    Ok(Done::Edge(done))
}

pub(crate) fn json(done: &EdgeDone) -> serde_json::Result<String> {
    match done {
        EdgeDone::Shown(shown) => serde_json::to_string_pretty(shown),
        EdgeDone::On(view) | EdgeDone::Off(view) => serde_json::to_string_pretty(view),
    }
}

pub(crate) fn text(done: &EdgeDone) -> String {
    match done {
        EdgeDone::On(view) => format!(
            "Edge mode is on: every app answers at {}, {}.\nWeft's names point there now; point each custom \
             domain's A record at {} too.",
            view.address,
            held(view),
            view.address
        ),
        EdgeDone::Off(view) | EdgeDone::Shown(EdgeShown { edge: Some(view) }) if view.ending.is_some() => {
            format!(
                "Edge mode is off: every app answers at its own server's address again, and {} is given back to {} \
                 at {}, once resolvers have let it go.",
                view.address,
                view.cloud,
                when(view.given_back_at)
            )
        }
        EdgeDone::Off(view) | EdgeDone::Shown(EdgeShown { edge: Some(view) }) => {
            format!("Every app answers at {} ({}), {}.", view.address, view.cloud, held(view))
        }
        EdgeDone::Shown(EdgeShown { edge: None }) => {
            "Edge mode is off: each app answers at its own server's \
                                                      address. Turn it on with `weft edge enable --cloud \
                                                      <provider>`: one permanent address for every app, \
                                                      starting with one online production server and adding \
                                                      automatic failover standby when a second joins."
                .to_owned()
        }
    }
}

/// `held by srv_1, with srv_2 standing by (HA standby active)`.
fn held(view: &EdgeView) -> String {
    match (&view.holder, &view.standby) {
        (Some(holder), Some(standby)) => {
            format!("held by {holder}, with {standby} standing by (HA standby active)")
        }
        (Some(holder), None) => format!(
            "held by {holder}, with nothing standing by (single-server mode: standby activates automatically when a \
             second online production server joins)"
        ),
        (None, _) => format!(
            "held by no server: none in {} can hold it now, so each app answers at its own server's address until one \
             can",
            view.cloud
        ),
    }
}

fn when(at: Option<u64>) -> String {
    at.map_or_else(|| "once a pass looks".to_owned(), |at| Timestamp::from_millis(at).iso8601())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn view(holder: Option<&str>, standby: Option<&str>, ending: Option<u64>) -> EdgeView {
        EdgeView {
            cloud: "hetzner".into(),
            address: "95.217.0.50".into(),
            holder: holder.map(Into::into),
            standby: standby.map(Into::into),
            since: 0,
            ending,
            given_back_at: ending.map(|at| at + 120_000),
        }
    }

    #[test]
    fn says_where_every_app_answers_and_who_holds_it() {
        let on = text(&EdgeDone::On(view(Some("srv_1"), Some("srv_2"), None)));
        assert!(on.starts_with(
            "Edge mode is on: every app answers at 95.217.0.50, held by srv_1, with srv_2 standing by (HA standby \
             active)."
        ));
        let single_on = text(&EdgeDone::On(view(Some("srv_1"), None, None)));
        assert!(single_on.starts_with(
            "Edge mode is on: every app answers at 95.217.0.50, held by srv_1, with nothing standing by \
             (single-server mode: standby activates automatically when a second online production server joins)."
        ));
        let shown = EdgeDone::Shown(EdgeShown { edge: Some(view(Some("srv_2"), None, None)) });
        assert_eq!(
            text(&shown),
            "Every app answers at 95.217.0.50 (hetzner), held by srv_2, with nothing standing by (single-server \
             mode: standby activates automatically when a second online production server joins)."
        );
        let nobody = EdgeDone::Shown(EdgeShown { edge: Some(view(None, None, None)) });
        assert!(text(&nobody).ends_with(
            "held by no server: none in hetzner can hold it now, so each app answers at its own server's address \
             until one can."
        ));
        assert!(text(&EdgeDone::Shown(EdgeShown { edge: None })).starts_with("Edge mode is off"));
    }

    #[test]
    fn says_when_an_address_turned_off_is_given_back() {
        let off = text(&EdgeDone::Off(view(Some("srv_1"), Some("srv_2"), Some(0))));
        assert!(off.contains("95.217.0.50 is given back to hetzner at 1970-01-01T00:02:00.000Z"), "{off}");
        let shown = EdgeDone::Shown(EdgeShown { edge: Some(view(Some("srv_1"), None, Some(0))) });
        assert_eq!(text(&shown), off);
    }
}
