//! `weft edge` (decision 0086): one permanent address for every app of the team in a connected cloud account,
//! starting with one online production server and adding automatic failover standby once a second joins.

use weft_contracts::{ApiError, DomainView, EdgeShown, EdgeView, EnableEdge};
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
            "Edge mode is on: every app answers at {}, {}.\nThe names Weft publishes move there within a minute or \
             two; point each custom domain's A record at {} too.",
            view.address,
            held(view),
            view.address
        ),
        EdgeDone::Off(view) | EdgeDone::Shown(EdgeShown { edge: Some(view) }) if view.ending.is_some() => {
            let off = format!(
                "Edge mode is off: every app answers at its own server's address again, and {} is given back to {} \
                 {}.",
                view.address,
                view.cloud,
                when(view.given_back_at)
            );
            let left = view.repoint.iter().map(|domain| repointed(view, domain));
            std::iter::once(off).chain(left).collect::<Vec<_>>().join("\n")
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
    at.map_or_else(
        || "two minutes after the last of Weft's names has left it".to_owned(),
        |at| format!("at {}, once resolvers have let it go", Timestamp::from_millis(at).iso8601()),
    )
}

/// The record a person makes in place of the one they may have pointed at the address.
fn repointed(view: &EdgeView, domain: &DomainView) -> String {
    let (name, address) = (&domain.domain, &view.address);
    let to = match domain.records.as_slice() {
        [] => "at the server its production runs on, whose agent has not said its address yet".to_owned(),
        records => {
            let values: Vec<&str> = records.iter().map(|record| record.value.as_str()).collect();
            format!("at {}", values.join(" and "))
        }
    };
    format!(
        "{name}: {} gives {address} to another customer then, so if that is its A record, point it {to}",
        view.cloud
    )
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
            repoint: Vec::new(),
        }
    }

    #[test]
    fn says_where_every_app_answers_and_who_holds_it() {
        let on = text(&EdgeDone::On(view(Some("srv_1"), Some("srv_2"), None)));
        assert!(on.starts_with(
            "Edge mode is on: every app answers at 95.217.0.50, held by srv_1, with srv_2 standing by (HA standby \
             active)."
        ));
        assert!(
            on.ends_with(
                "\nThe names Weft publishes move there within a minute or two; point each custom domain's A record at \
                 95.217.0.50 too."
            ),
            "asked for, and not done as this is said: {on}"
        );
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
        let waits = EdgeView { given_back_at: None, ..view(Some("srv_1"), None, Some(0)) };
        let waits = text(&EdgeDone::Off(waits));
        assert!(waits.ends_with("two minutes after the last of Weft's names has left it."), "{waits}");
    }

    #[test]
    fn says_each_custom_domain_that_may_still_point_at_the_address_that_goes_to_another_customer() {
        let domain = |domain: &str, value: Option<&str>| DomainView {
            domain: domain.into(),
            url: format!("https://{domain}"),
            records: value
                .map(|value| weft_contracts::DomainRecord {
                    kind: "A".into(),
                    name: "@".into(),
                    zone: domain.into(),
                    value: value.into(),
                })
                .into_iter()
                .collect(),
            status: None,
            status_detail: None,
        };
        let repoint = vec![domain("shop.example", Some("203.0.113.1")), domain("new.example", None)];
        let off = text(&EdgeDone::Off(EdgeView { repoint, ..view(Some("srv_1"), None, Some(0)) }));
        let lines: Vec<&str> = off.lines().skip(1).collect();
        assert_eq!(
            lines,
            [
                "shop.example: hetzner gives 95.217.0.50 to another customer then, so if that is its A record, point \
                 it at 203.0.113.1",
                "new.example: hetzner gives 95.217.0.50 to another customer then, so if that is its A record, point \
                 it at the server its production runs on, whose agent has not said its address yet",
            ]
        );
    }
}
