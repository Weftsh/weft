//! Wire Weft's names to a DNS publisher from the control plane's environment (decision 0050, 0195).

use weft_adapter_cloudflare::Cloudflare;
use weft_adapter_digitalocean_dns::DigitalOcean;
use weft_adapter_nameserver::{Authority, NameServer, Serving};
use weft_adapter_route53::Route53;

use crate::config::Config;
use crate::loops::Loops;
use crate::names::{self, Publisher, Settings};
use crate::state::{AppState, Stores};

/// Weft's names in DNS, where the operator says (decision 0050): answered by the control plane itself
/// (`WEFT_DNS_LISTEN`) or published in their Cloudflare zones (`WEFT_CLOUDFLARE_TOKEN`), Route 53 hosted
/// zones (`WEFT_ROUTE53_ACCESS_KEY_ID`) or DigitalOcean domains (`WEFT_DIGITALOCEAN_DNS_TOKEN`, decision
/// 0195), with the loop that keeps them where apps run. What answers, when the control plane does, comes back as
/// loops of their own, for it to go on until the last request is answered.
pub async fn publish_names<S: Stores>(
    state: &AppState<S>,
    config: &Config,
    loops: &mut Loops,
) -> anyhow::Result<Loops> {
    let settings =
        Settings::from_env(|key| std::env::var(key).ok(), &config.public_url).map_err(anyhow::Error::msg)?;
    let domains = [config.platform_domain.as_str(), config.previews_domain.as_str()];
    let Some(settings) = settings else {
        eprintln!(
            "app names are not published: set WEFT_DNS_LISTEN to answer for {} and {} here, or WEFT_CLOUDFLARE_TOKEN, \
             WEFT_ROUTE53_ACCESS_KEY_ID or WEFT_DIGITALOCEAN_DNS_TOKEN to publish them in their Cloudflare, Route 53 \
             or DigitalOcean zones",
            domains[0], domains[1]
        );
        return Ok(Loops::default());
    };
    let (settle, private) = (settings.settle(), settings.private);
    let also = if private { "; private addresses are published too" } else { "" };
    match settings.publisher {
        Publisher::Answer { listen, nameservers } => {
            let named: Vec<&str> = nameservers.iter().map(String::as_str).collect();
            let authority =
                Authority::new(&domains, &named).map_err(|e| anyhow::anyhow!("WEFT_DNS_NAMESERVERS: {e}"))?;
            let server = NameServer::new(authority);
            let serving =
                server.serve(listen).await.map_err(|e| anyhow::anyhow!("WEFT_DNS_LISTEN {listen}: {e}"))?;
            eprintln!(
                "app names under {} and {} are answered at {} over UDP and TCP; name servers: {}{also}",
                domains[0],
                domains[1],
                serving.address,
                nameservers.join(", ")
            );
            loops.start("names", names::run(state.clone(), server, private, settle));
            Ok(answering(serving))
        }
        Publisher::Route53 { credentials, api } => {
            eprintln!(
                "app names under {} and {} are published in their Route 53 hosted zones{also}",
                domains[0], domains[1]
            );
            loops.start(
                "names",
                names::run(state.clone(), Route53::at(&api, credentials, &domains), private, settle),
            );
            Ok(Loops::default())
        }
        Publisher::Cloudflare { token, api } => {
            eprintln!(
                "app names under {} and {} are published in their Cloudflare zones{also}",
                domains[0], domains[1]
            );
            loops.start(
                "names",
                names::run(state.clone(), Cloudflare::at(&api, &token, &domains), private, settle),
            );
            Ok(Loops::default())
        }
        Publisher::DigitalOcean { token, api } => {
            eprintln!(
                "app names under {} and {} are published in their DigitalOcean domains{also}",
                domains[0], domains[1]
            );
            loops.start(
                "names",
                names::run(state.clone(), DigitalOcean::at(&api, &token, &domains), private, settle),
            );
            Ok(Loops::default())
        }
    }
}

/// The name server's two loops, held: one that ended would leave every name with half its answers, or none, and a
/// control plane that says it is well.
pub fn answering(serving: Serving) -> Loops {
    let mut answering = Loops::default();
    answering.start("name server over UDP", serving.udp);
    answering.start("name server over TCP", serving.tcp);
    answering
}
