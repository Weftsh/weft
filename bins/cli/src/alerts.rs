//! `weft alerts` (decision 0100): the addresses the team's alerts are mailed to, each confirmed by a link mailed to it
//! before it gets anything.

use clap::{Args, Subcommand};
use weft_contracts::{AddAlertAddress, AlertAddressAdded, AlertAddressRemoved, AlertAddressView, ApiError};

use crate::Done;
use crate::client::{Client, segment};

/// `weft alerts`: lists the addresses, or names or removes one.
#[derive(Debug, Args)]
pub struct AlertsArgs {
    #[command(subcommand)]
    pub command: Option<AlertsCommand>,
}

#[derive(Debug, Subcommand)]
pub enum AlertsCommand {
    /// Mail the team's alerts (a server offline or back, production down or back up, the servers limit near, a
    /// takedown) to an address, once someone opens the link mailed to it and confirms
    Add {
        /// The email address, such as ops@example.com
        address: String,
    },
    /// Stop mailing the team's alerts to an address, at once
    Remove {
        /// The email address, from `weft alerts`
        address: String,
    },
}

/// What `weft alerts` did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum AlertsDone {
    Listed(Vec<AlertAddressView>),
    Added(AlertAddressAdded),
    Removed(AlertAddressRemoved),
}

pub(crate) fn execute(client: &Client, command: Option<AlertsCommand>) -> Result<Done, ApiError> {
    let done = match command {
        None => AlertsDone::Listed(client.get("/v1/alerts")?),
        Some(AlertsCommand::Add { address }) => {
            AlertsDone::Added(client.post("/v1/alerts", &AddAlertAddress { address })?)
        }
        Some(AlertsCommand::Remove { address }) => {
            AlertsDone::Removed(client.delete(&format!("/v1/alerts/{}", segment(&address)))?)
        }
    };
    Ok(Done::Alerts(done))
}

pub(crate) fn json(done: &AlertsDone) -> serde_json::Result<String> {
    match done {
        AlertsDone::Listed(list) => serde_json::to_string_pretty(list),
        AlertsDone::Added(added) => serde_json::to_string_pretty(added),
        AlertsDone::Removed(removed) => serde_json::to_string_pretty(removed),
    }
}

pub(crate) fn text(done: &AlertsDone) -> String {
    match done {
        AlertsDone::Listed(list) if list.is_empty() => {
            "No addresses yet: the team's alerts are only in its activity log (`weft activity`). Mail them with \
             `weft alerts add <address>`."
                .to_owned()
        }
        AlertsDone::Listed(list) => listed(list),
        AlertsDone::Added(AlertAddressAdded { address, confirmed: false }) => format!(
            "{address} will get alerts once it confirms: a link is on its way, which works for a day, and nothing is \
             mailed there until someone opens it and presses Confirm."
        ),
        AlertsDone::Added(AlertAddressAdded { address, confirmed: true }) => {
            format!("{address} is confirmed already: the team's alerts are mailed there.")
        }
        AlertsDone::Removed(AlertAddressRemoved { address, removed: true }) => {
            format!("Removed {address}: no more alerts are mailed there.")
        }
        AlertsDone::Removed(AlertAddressRemoved { address, removed: false }) => {
            format!("The team does not name {address}: nothing changed.")
        }
    }
}

fn listed(list: &[AlertAddressView]) -> String {
    let width = list.iter().map(|a| a.address.len()).max().unwrap_or(0);
    list.iter()
        .map(|a| {
            let state = if a.confirmed_at.is_some() {
                "confirmed"
            } else {
                "waiting for confirmation: nothing is mailed to it until someone opens its link"
            };
            format!("{:width$}  {state}", a.address)
        })
        .collect::<Vec<_>>()
        .join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn address(address: &str, confirmed_at: Option<u64>) -> AlertAddressView {
        AlertAddressView { address: address.to_owned(), added_at: 1, confirmed_at }
    }

    #[test]
    fn lists_each_address_confirmed_or_waiting() {
        let list = vec![address("ops@example.com", Some(2)), address("dev@example.com", None)];
        assert_eq!(
            text(&AlertsDone::Listed(list)),
            "ops@example.com  confirmed\n\
             dev@example.com  waiting for confirmation: nothing is mailed to it until someone opens its link"
        );
        assert!(text(&AlertsDone::Listed(Vec::new())).contains("weft alerts add"));
    }
}
