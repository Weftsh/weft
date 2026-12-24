//! What the control plane reaches out to (decision 0111): each host its settings name, said once as it starts so an
//! operator can let exactly those through a firewall or an egress proxy, and the addresses teams name (their buckets,
//! their servers over SSH, their productions), which it reaches only where they are public unless a setting says
//! otherwise. A URL's user and password never reach the log.

use crate::Config;
use crate::config::PostHogSettings;

/// A host the control plane's settings make it reach, as `host:port`, and what for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reach {
    pub host: String,
    pub why: &'static str,
}

/// Every host the settings make the control plane reach, in the order an operator reads them: `config`, the mail
/// `relay` (`host:port`) when alerts are mailed, and the rest of the environment through `get` (DNS publishing, the
/// domain resolver, uptime's stand-in).
pub fn reaches(config: &Config, relay: Option<&str>, get: &impl Fn(&str) -> Option<String>) -> Vec<Reach> {
    let mut found = Vec::new();
    if let Some(url) = &config.database_url {
        add(&mut found, url, "what it keeps (WEFT_DATABASE_URL)");
    }
    let github = &config.github_urls;
    if config.github_app.is_some() {
        add(&mut found, &github.web, "GitHub sign-in");
    }
    if config.github_app.is_some() || config.weft_app.is_some() || config.github_token.is_some() {
        add(&mut found, &github.api, "GitHub's API: who signed in, Weft's GitHub App, pull request comments");
    }
    let clouds = &config.cloud_apis;
    let api = |set: &Option<String>, usual: &'static str| set.clone().unwrap_or_else(|| usual.to_owned());
    add(
        &mut found,
        &api(&clouds.digitalocean, weft_adapter_cloud::DIGITALOCEAN_API),
        "servers in a team's DigitalOcean account",
    );
    add(
        &mut found,
        &api(&clouds.hetzner, weft_adapter_cloud::HETZNER_API),
        "servers in a team's Hetzner account",
    );
    add(&mut found, &api(&clouds.vultr, weft_adapter_cloud::VULTR_API), "servers in a team's Vultr account");
    add(&mut found, &api(&config.vercel_api, weft_adapter_vercel::API), "projects imported from Vercel");
    if let Ok(Some(names)) = crate::names_settings::Settings::from_env(get, &config.public_url) {
        match names.publisher {
            crate::names_settings::Publisher::Cloudflare { api, .. } => {
                add(&mut found, &api, "Weft's names in Cloudflare");
            }
            crate::names_settings::Publisher::Route53 { api, .. } => {
                add(&mut found, &api, "Weft's names in Route 53");
            }
            crate::names_settings::Publisher::DigitalOcean { api, .. } => {
                add(&mut found, &api, "Weft's names in DigitalOcean Domains");
            }
            crate::names_settings::Publisher::Answer { .. } => {}
        }
    }
    if let Some(relay) = relay {
        found.push(Reach { host: relay.to_owned(), why: "alerts by email (WEFT_SMTP_URL)" });
    }
    if let Some(stripe) = &config.stripe {
        add(&mut found, &stripe.api, "billing through Stripe");
    }
    if let Some(web_risk) = &config.web_risk {
        add(
            &mut found,
            web_risk.api.as_deref().unwrap_or(weft_adapter_webrisk::API),
            "apps' addresses checked with Web Risk",
        );
    }
    if let Some(posthog) = &config.posthog {
        let logs = crate::posthog_log_settings::sent_from(Some(posthog), get).ok().flatten().is_some();
        let why = if logs {
            "product analytics and the control plane's own log lines in PostHog"
        } else {
            "product analytics in PostHog"
        };
        add(&mut found, &posthog.host, why);
    }
    match get("WEFT_DOMAIN_RESOLVER").map(|v| v.trim().to_owned()).filter(|v| !v.is_empty()) {
        Some(resolver) => {
            found.push(Reach { host: resolver, why: "custom domains looked up (WEFT_DOMAIN_RESOLVER)" });
        }
        None => found.push(Reach {
            host: "the first nameserver in /etc/resolv.conf, port 53".to_owned(),
            why: "custom domains looked up",
        }),
    }
    if let Some(via) = get("WEFT_UPTIME_VIA").map(|v| v.trim().to_owned()).filter(|v| !v.is_empty()) {
        found.push(Reach {
            host: via,
            why: "uptime checks, in place of each production's address (WEFT_UPTIME_VIA)",
        });
    }
    found
}

/// Adds the host `url` names, when it names one.
fn add(found: &mut Vec<Reach>, url: &str, why: &'static str) {
    if let Some(host) = authority(url) {
        found.push(Reach { host, why });
    }
}

/// Where PostHog is, for the lines that say what goes there.
pub fn posthog_at(posthog: &PostHogSettings) -> String {
    authority(&posthog.host).unwrap_or_else(|| "a WEFT_POSTHOG_HOST that is no URL".to_owned())
}

/// The lines the control plane logs as it starts: each host, and the addresses teams name.
pub fn said(config: &Config, relay: Option<&str>, get: &impl Fn(&str) -> Option<String>) -> String {
    let mut lines = vec!["the control plane reaches out to:".to_owned()];
    lines.extend(
        reaches(config, relay, get).into_iter().map(|reach| format!("  {}: {}", reach.host, reach.why)),
    );
    let dns_private = crate::names_settings::private_addresses(get).unwrap_or(false);
    let reach = |what: &str, private: bool, setting: &str| {
        if private {
            format!("  {what}, at any address ({setting}=1)")
        } else {
            format!("  {what}, at public addresses only")
        }
    };
    lines.push("and the addresses teams name, directly and never through a proxy:".to_owned());
    lines.push(reach("their buckets' endpoints", config.private_buckets, "WEFT_STORAGE_PRIVATE_ENDPOINTS"));
    lines.push(reach("their servers, over SSH", config.private_ssh, "WEFT_SSH_PRIVATE_ADDRESSES"));
    lines
        .push("  their productions, checked from outside once a minute, at public addresses only".to_owned());
    lines.push(reach(
        "their custom domains, their certificates checked",
        dns_private,
        "WEFT_DNS_PRIVATE_ADDRESSES",
    ));
    lines.join("\n")
}

/// `host:port` of a URL, the scheme's port when it names none. Whatever comes before the last `@` is left out, so a
/// password is never said, even one with a `/` or a `@` of its own in it.
fn authority(url: &str) -> Option<String> {
    let (scheme, rest) = url.split_once("://")?;
    let after_user = rest.rsplit_once('@').map_or(rest, |(_, after)| after);
    let host = after_user.split(['/', '?', '#']).next()?;
    if host.is_empty() {
        return None;
    }
    let has_port = match host.rsplit_once(']') {
        Some((_, after)) => after.starts_with(':'),
        None => host.contains(':'),
    };
    if has_port {
        return Some(host.to_owned());
    }
    let port = match scheme {
        "http" => 80,
        "https" => 443,
        "postgres" | "postgresql" => 5432,
        "smtps" => 465,
        "smtp" => 587,
        _ => return Some(host.to_owned()),
    };
    Some(format!("{host}:{port}"))
}

#[cfg(test)]
#[path = "egress_tests.rs"]
mod tests;
