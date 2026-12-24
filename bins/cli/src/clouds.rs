//! `weft clouds` and `weft servers create | destroy` (decision 0021): cloud accounts, and the servers Weft
//! creates in them; and `weft servers remove` (decision 0063) for the servers it did not.

use std::io::BufRead;

use weft_contracts::{
    ActivityView, ApiError, CloudServerCreated, CloudView, ConnectCloud, ErrorCode, ListSizes, SetLimit,
    SetScaling, SetSize, SizesView, token_variable,
};
use weft_domain::MonthlyPrice;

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
        CloudsCommand::Connect { provider, region, max_servers, size, leave_servers } => {
            let variable = token_variable(&provider).ok_or_else(|| {
                ApiError::new(
                    ErrorCode::InvalidInput,
                    format!(
                        "`{provider}` is not a cloud Weft creates servers in: digitalocean, hetzner or vultr"
                    ),
                )
            })?;
            let token = crate::secret::read(env, variable, input, &format!("{provider} token"))?;
            let request = ConnectCloud { provider, region, max_servers, token, size, leave_servers };
            client.post("/v1/clouds", &request).map(Done::CloudConnected)
        }
        CloudsCommand::List => client.get("/v1/clouds").map(Done::Clouds),
        CloudsCommand::Disconnect { provider } => {
            client.delete(&format!("/v1/clouds/{}", segment(&provider))).map(Done::CloudDisconnected)
        }
        CloudsCommand::Scaling { provider, mode } => client
            .put(&format!("/v1/clouds/{}/scaling", segment(&provider)), &SetScaling { mode })
            .map(|view| Done::CloudChanged(view, Changed::Scaling)),
        CloudsCommand::Limit { provider, max_servers } => client
            .put(&format!("/v1/clouds/{}/limit", segment(&provider)), &SetLimit { max_servers })
            .map(|view| Done::CloudChanged(view, Changed::Limit)),
        CloudsCommand::Size { provider, size } => client
            .put(&format!("/v1/clouds/{}/size", segment(&provider)), &SetSize { size })
            .map(|view| Done::CloudChanged(view, Changed::Size)),
        CloudsCommand::Sizes { provider } => {
            client.get(&format!("/v1/clouds/{}/sizes", segment(&provider))).map(Done::CloudSizes)
        }
        CloudsCommand::SizesFor { provider, region } => {
            let variable = token_variable(&provider).ok_or_else(|| not_a_cloud(&provider))?;
            let token = crate::secret::read(env, variable, input, &format!("{provider} token"))?;
            let request = ListSizes { provider, region, token };
            client.post("/v1/clouds/sizes", &request).map(Done::CloudSizes)
        }
    }
}

/// What a change to an account changed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Changed {
    Scaling,
    Limit,
    Size,
}

pub(crate) fn changed(view: &CloudView, changed: Changed) -> String {
    match changed {
        Changed::Scaling => scaling(view),
        Changed::Limit => format!("{} may now run {}.", view.provider, up_to(view, "")),
        Changed::Size => format!(
            "{} now makes servers of {} from now on{}; those already made keep their size.",
            view.provider,
            view.size,
            price(view).map_or_else(String::new, |each| format!(", {} a month each", each.words()))
        ),
    }
}

/// `up to 5 servers, about €22.55 a month at most: €4.51 each`, or that the provider did not say (decision 0073). Where
/// it runs servers that cost something else, that price is a new one's alone. `there` follows the servers: ` there`, or
/// nothing.
fn up_to(view: &CloudView, there: &str) -> String {
    let servers = if view.max_servers == 1 {
        format!("1 server{there}")
    } else {
        format!("up to {} servers{there}", view.max_servers)
    };
    match (price(view), &view.most_a_month) {
        (Some(each), Some(most)) => {
            let alike = each.times(view.max_servers).words() == *most;
            let each_of = if alike { "each" } else { "for each new one" };
            format!("{servers}, about {most} a month at most: {} {each_of}", each.words())
        }
        (Some(each), None) => {
            format!(
                "{servers}, {} a month for each new one; what those it runs cost is not known",
                each.words()
            )
        }
        (None, _) => format!("{servers}; {} did not say what one costs a month", view.provider),
    }
}

fn price(view: &CloudView) -> Option<MonthlyPrice> {
    Some(MonthlyPrice { cents: view.price_cents?, currency: view.currency.clone()? })
}

/// How the autoscaler now treats an account.
fn scaling(view: &CloudView) -> String {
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
    let (id, held) = (&gone.id, bucket_key(gone.bucket_key.as_ref()));
    let said = match (&gone.left, gone.taken_off) {
        // Its key's line, last, so it copies whole.
        (Some(left), true) => format!("Removed {id} and took Weft off it.{held}\n{left}"),
        (Some(left), false) => format!("Removed {id}: its agent is answered no more.\n{left}.{held}"),
        (None, true) => format!("Removed {id} and took Weft off it.{held}"),
        (None, false) => format!("Removed {id}.{held}"),
    };
    with_repoint(said, id, &gone.repoint)
}

pub(crate) fn destroyed(gone: &weft_contracts::CloudServerDestroyed) -> String {
    let held = bucket_key(gone.bucket_key.as_ref());
    with_repoint(format!("Destroyed {} in {}.{held}", gone.id, gone.provider), &gone.id, &gone.repoint)
}

/// A line on the bucket's key a server that left was handed, and what to do about it (decision 0063).
fn bucket_key(held: Option<&weft_contracts::BucketKeyHeld>) -> String {
    held.map(|held| format!("\n{}.", held.advice)).unwrap_or_default()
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
        "Connected {} in {}: Weft may run {}. Create one with `weft servers create {}`.",
        view.provider,
        view.region,
        up_to(view, " there"),
        view.provider
    )
}

pub(crate) fn listed(views: &[CloudView]) -> String {
    if views.is_empty() {
        return "No cloud accounts. Connect one with `weft clouds connect <digitalocean|hetzner|vultr> --region \
                <region> --max-servers <n>`."
            .to_owned();
    }
    let mut lines = vec![format!(
        "{:<14} {:<8} {:<6} {:<14} {:<10} SERVERS",
        "PROVIDER", "REGION", "MAX", "MOST A MONTH", "SCALING"
    )];
    for view in views {
        let servers = if view.servers.is_empty() { "-".to_owned() } else { view.servers.join(", ") };
        let most = view.most_a_month.as_deref().unwrap_or("unknown");
        lines.push(format!(
            "{:<14} {:<8} {:<6} {most:<14} {:<10} {servers}",
            view.provider, view.region, view.max_servers, view.scaling
        ));
    }
    // Near or at its limit, an account says what happens next and how to raise it (decision 0073).
    for view in views {
        let raise = view.raise_to.map_or_else(String::new, |to| {
            format!(": raise it with `weft clouds limit {} {to}`", view.provider)
        });
        match view.headroom.as_str() {
            "near" => lines.push(format!(
                "{} is near its limit, {} of {}: one more server and Weft adds no more{raise}",
                view.provider,
                view.servers.len(),
                view.max_servers
            )),
            "at-limit" => {
                lines.push(format!(
                    "{} is at its limit of {}: Weft adds no servers, and apps keep serving on what exists{raise}",
                    view.provider, view.max_servers
                ));
                // Why its apps stay where they are, and what would help (decision 0254).
                lines.extend(view.stays.iter().map(|sentence| format!("  {sentence}")));
            }
            _ => {}
        }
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

fn not_a_cloud(provider: &str) -> ApiError {
    ApiError::new(
        ErrorCode::InvalidInput,
        format!("`{provider}` is not a cloud Weft creates servers in: digitalocean, hetzner or vultr"),
    )
}

/// The sizes a provider offers, smallest first, with the account's own marked.
pub(crate) fn sizes(view: &SizesView) -> String {
    let mut lines = vec![format!(
        "{} in {}: the size Weft picks is {}{}",
        view.provider,
        view.region,
        view.default,
        view.current.as_ref().map_or_else(String::new, |c| format!("; this account makes servers of {c}"))
    )];
    if view.sizes.is_empty() {
        lines.push(format!("{} offers no size there just now.", view.provider));
        return lines.join("\n");
    }
    lines.push(format!("{:<18} {:<6} {:<8} {:<6} {:<10} ", "SIZE", "VCPUS", "MEMORY", "DISK", "A MONTH"));
    for size in &view.sizes {
        let memory = if size.memory_mb % 1024 == 0 {
            format!("{} GB", size.memory_mb / 1024)
        } else {
            format!("{:.1} GB", f64::from(size.memory_mb) / 1024.0)
        };
        let price = match (size.price_cents, size.currency.as_deref()) {
            (Some(cents), Some(currency)) => MonthlyPrice { cents, currency: currency.to_owned() }.words(),
            _ => "unknown".to_owned(),
        };
        let marks: Vec<&str> =
            [(size.default, "default"), (view.current.as_deref() == Some(size.size.as_str()), "current")]
                .into_iter()
                .filter_map(|(on, mark)| on.then_some(mark))
                .collect();
        let marks = if marks.is_empty() { String::new() } else { format!(" ({})", marks.join(", ")) };
        lines.push(
            format!(
                "{:<18} {:<6} {:<8} {:<6} {:<10}{marks}",
                size.size,
                size.vcpus,
                memory,
                format!("{} GB", size.disk_gb),
                price
            )
            .trim_end()
            .to_owned(),
        );
    }
    lines.push(format!(
        "Pick one with `weft clouds size {} <size>`, or when connecting with `--size <size>`.",
        view.provider
    ));
    lines.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn view(most_a_month: Option<&str>, price_cents: Option<u64>) -> CloudView {
        serde_json::from_value(serde_json::json!({
            "provider": "hetzner",
            "region": "fsn1",
            "max_servers": 3,
            "servers": ["srv_1", "srv_2"],
            "price_cents": price_cents,
            "currency": price_cents.map(|_| "EUR"),
            "most_a_month": most_a_month,
        }))
        .unwrap()
    }

    #[test]
    fn says_what_an_account_costs_at_most_as_the_control_plane_works_it_out() {
        let limited = |view: &CloudView| changed(view, Changed::Limit);
        assert_eq!(
            limited(&view(Some("€13.53"), Some(451))),
            "hetzner may now run up to 3 servers, about €13.53 a month at most: €4.51 each."
        );
        // Two it runs were made of a larger size, at €16.49: they are billed at that whatever the next one costs.
        assert_eq!(
            limited(&view(Some("€37.49"), Some(451))),
            "hetzner may now run up to 3 servers, about €37.49 a month at most: €4.51 for each new one."
        );
        assert_eq!(
            limited(&view(None, Some(451))),
            "hetzner may now run up to 3 servers, €4.51 a month for each new one; what those it runs cost is not known."
        );
        assert_eq!(
            limited(&view(None, None)),
            "hetzner may now run up to 3 servers; hetzner did not say what one costs a month."
        );
        assert!(listed(&[view(Some("€37.49"), Some(451))]).contains("€37.49"));
    }

    /// As the control plane says it, under the line that says the account is at its limit; one from before says nothing.
    #[test]
    fn says_under_an_account_at_its_limit_why_its_apps_stay() {
        let mut full = CloudView { headroom: "at-limit".to_owned(), ..view(None, None) };
        let at_limit =
            "hetzner is at its limit of 3: Weft adds no servers, and apps keep serving on what exists";
        assert!(listed(std::slice::from_ref(&full)).ends_with(at_limit));
        let sentences =
            ["srv_3 has 88% of its memory free, and nothing can move there.", "srv_3 only builds."];
        full.stays = sentences.map(str::to_owned).to_vec();
        let [unused, builds] = sentences;
        assert!(listed(&[full]).ends_with(&format!("{at_limit}\n  {unused}\n  {builds}")));
    }
}
