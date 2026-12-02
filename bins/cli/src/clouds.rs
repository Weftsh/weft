//! `weft clouds` and `weft servers create | destroy` (decision 0021): cloud accounts, and the servers Weft
//! creates in them.

use std::io::BufRead;

use weft_contracts::{ApiError, CloudServerCreated, CloudView, ConnectCloud, ErrorCode, token_variable};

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
    }
}

pub(crate) fn create(client: &Client, provider: &str) -> Result<Done, ApiError> {
    let path = format!("/v1/clouds/{}/servers", segment(provider));
    client.post(&path, &serde_json::json!({})).map(Done::CloudServerCreated)
}

pub(crate) fn destroy(client: &Client, id: &str) -> Result<Done, ApiError> {
    client.delete(&format!("/v1/servers/{}", segment(id))).map(Done::CloudServerDestroyed)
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
    let mut lines = vec![format!("{:<14} {:<8} {:<6} SERVERS", "PROVIDER", "REGION", "MAX")];
    for view in views {
        let servers = if view.servers.is_empty() { "-".to_owned() } else { view.servers.join(", ") };
        lines.push(format!("{:<14} {:<8} {:<6} {servers}", view.provider, view.region, view.max_servers));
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
