//! `weft clouds` and `weft servers create | destroy` (decision 0021): cloud accounts, and the servers Weft
//! creates in them; and `weft servers remove` (decision 0063) for the servers it did not.

use std::io::BufRead;

use weft_contracts::{
    ActivityView, ApiError, CloudServerCreated, CloudView, ConnectCloud, ErrorCode, SetScaling,
    token_variable,
};

use crate::Done;
use crate::args::CloudsCommand;
use crate::client::{Client, segment};

pub(crate) fn execute(
    client: &Client,
    command: CloudsCommand,
    env: &impl Fn(&str) -> Option<String>,
    input: &mut dyn BufRead,
) -> Result<Done, ApiError> {
    match command {
        CloudsCommand::Connect { provider, region, max_servers } => {
            let variable = token_variable(&provider).ok_or_else(|| {
                ApiError::new(
                    ErrorCode::InvalidInput,
                    format!(
                        "`{provider}` is not a cloud Weft creates servers in: digitalocean, hetzner or vultr"
                    ),
                )
            })?;
            let token = crate::secret::read(env, variable, input, &format!("{provider} token"))?;
            let request = ConnectCloud { provider, region, max_servers, token };
            client.post("/v1/clouds", &request).map(Done::CloudConnected)
        }
        CloudsCommand::List => client.get("/v1/clouds").map(Done::Clouds),
        CloudsCommand::Disconnect { provider } => {
            client.delete(&format!("/v1/clouds/{}", segment(&provider))).map(Done::CloudDisconnected)
        }
        CloudsCommand::Scaling { provider, mode } => client
            .put(&format!("/v1/clouds/{}/scaling", segment(&provider)), &SetScaling { mode })
            .map(Done::CloudScaling),
    }
}

/// How the autoscaler now treats an account.
pub(crate) fn scaling(view: &CloudView) -> String {
    match view.scaling.as_str() {
        "on" => format!(
            "Autoscaling is on in {}: Weft adds and removes servers there as load changes.",
            view.provider
        ),
        "dry-run" => format!(
            "Autoscaling in {} is a dry run: `weft activity` says what it would do, and nothing is done.",
            view.provider
        ),
        _ => format!("Autoscaling is off in {}: servers are made and removed only by hand.", view.provider),
    }
}

/// The activity log, newest first: when, what (or `would …`), and why.
pub(crate) fn activity(entries: &[ActivityView], now: u64) -> String {
    if entries.is_empty() {
        return "Nothing yet: every change made here, and every server the autoscaler adds or removes (or would), \
                is written here."
            .to_owned();
    }
    let mut lines = Vec::new();
    for entry in entries {
        let ago = now.saturating_sub(entry.at) / 1000;
        let when = match ago {
            0..=59 => format!("{ago}s ago"),
            60..=3599 => format!("{}m ago", ago / 60),
            3600..=86_399 => format!("{}h ago", ago / 3600),
            _ => format!("{}d ago", ago / 86_400),
        };
        lines.push(format!("{when:<8} {}: {}", entry.by, entry.what));
        // A person's change says what it was; the autoscaler also says why.
        if !entry.why.is_empty() {
            lines.push(format!("         {}", entry.why));
        }
    }
    lines.join("\n")
}

pub(crate) fn create(client: &Client, provider: &str) -> Result<Done, ApiError> {
    let path = format!("/v1/clouds/{}/servers", segment(provider));
    client.post(&path, &serde_json::json!({})).map(Done::CloudServerCreated)
}

pub(crate) fn destroy(client: &Client, id: &str) -> Result<Done, ApiError> {
    client.delete(&format!("/v1/servers/{}", segment(id))).map(Done::CloudServerDestroyed)
}

/// A server Weft did not make, removed (decision 0063): the API's word on what is left on it, when anything is.
pub(crate) fn remove(client: &Client, id: &str) -> Result<Done, ApiError> {
    let path = format!("/v1/servers/{}/remove", segment(id));
    client.post(&path, &serde_json::json!({})).map(Done::ServerRemoved)
}

pub(crate) fn removed(gone: &weft_contracts::ServerRemoved) -> String {
    let said = match (&gone.left, gone.taken_off) {
        // Its key's line, last, so it copies whole.
        (Some(left), true) => format!("Removed {} and took Weft off it.\n{left}", gone.id),
        (Some(left), false) => format!("Removed {}: its agent is answered no more.\n{left}.", gone.id),
        (None, true) => format!("Removed {} and took Weft off it.", gone.id),
        (None, false) => format!("Removed {}.", gone.id),
    };
    with_repoint(said, &gone.id, &gone.repoint)
}

pub(crate) fn destroyed(gone: &weft_contracts::CloudServerDestroyed) -> String {
    with_repoint(format!("Destroyed {} in {}.", gone.id, gone.provider), &gone.id, &gone.repoint)
}

/// `said`, then each custom domain that still pointed at the server `id`, which forwarded it until now, with the
/// record to make by hand (decision 0071).
fn with_repoint(said: String, id: &str, repoint: &[weft_contracts::DomainView]) -> String {
    let mut lines = vec![said];
    for domain in repoint {
        match domain.records.as_slice() {
            [] => lines.push(format!(
                "{} still pointed at {id}: point its A record at the server production runs on, whose agent has not \
                 said its address yet",
                domain.domain
            )),
            records => lines.extend(records.iter().map(|record| {
                format!(
                    "{} still pointed at {id}: point its {} record at {}",
                    domain.domain, record.kind, record.value
                )
            })),
        }
    }
    lines.join("\n")
}

pub(crate) fn connected(view: &CloudView) -> String {
    format!(
        "Connected {} in {}: Weft may run up to {} servers there. Create one with `weft servers create {}`.",
        view.provider, view.region, view.max_servers, view.provider
    )
}

pub(crate) fn listed(views: &[CloudView]) -> String {
    if views.is_empty() {
        return "No cloud accounts. Connect one with `weft clouds connect <digitalocean|hetzner|vultr> --region \
                <region> --max-servers <n>`."
            .to_owned();
    }
    let mut lines =
        vec![format!("{:<14} {:<8} {:<6} {:<10} SERVERS", "PROVIDER", "REGION", "MAX", "SCALING")];
    for view in views {
        let servers = if view.servers.is_empty() { "-".to_owned() } else { view.servers.join(", ") };
        lines.push(format!(
            "{:<14} {:<8} {:<6} {:<10} {servers}",
            view.provider, view.region, view.max_servers, view.scaling
        ));
    }
    lines.join("\n")
}

pub(crate) fn created(server: &CloudServerCreated) -> String {
    let address = server.ipv4.as_deref().map_or_else(String::new, |ip| format!(" at {ip}"));
    format!(
        "Created {} in {} {}{address} ({}). It installs Weft as it first boots and shows as online in `weft \
         servers list` once its agent calls, in a few minutes.",
        server.id, server.provider, server.region, server.machine
    )
}
