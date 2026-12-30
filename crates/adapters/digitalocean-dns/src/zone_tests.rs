//! The `Dns` contract against a real DigitalOcean domain, on demand (`.github/workflows/vendors.yml`, decision
//! 0125), answering for what the stand-in in `stand_in.rs` answers for here.
//!
//! ```sh
//! WEFT_DIGITALOCEAN_DNS_TOKEN=... WEFT_DIGITALOCEAN_DNS_DOMAIN=weft-contract.example.com \
//!   cargo nextest run -p weft-adapter-digitalocean-dns --features digitalocean --test-threads 1 zone_tests
//! ```
//!
//! The token is what an operator gives the control plane: `SCOPES` on the domain that holds Weft's names. Each case publishes under a domain of its own beneath `WEFT_DIGITALOCEAN_DNS_DOMAIN`,
//! made from the system's randomness and given to the adapter as Weft's only domain, so the case lists and
//! changes nothing else; its guard removes what it published there, however it ended.

use weft_reach::Trust;
use weft_testkit::dns::{Domain, Leftovers};
use weft_testkit::real::{random_hex, setting};

use super::DigitalOcean;

async fn zone() -> (Domain<DigitalOcean>, Leftovers<DigitalOcean>) {
    let name = format!("c{}.{}", random_hex(8), setting("WEFT_DIGITALOCEAN_DNS_DOMAIN").trim_matches('.'));
    let domain = Domain::new(
        DigitalOcean::new(&setting("WEFT_DIGITALOCEAN_DNS_TOKEN"), &[&name], &Trust::default()),
        &name.to_lowercase(),
    );
    let guard = Leftovers::new(&domain, run);
    (domain, guard)
}

fn run<F: std::future::Future>(future: F) -> F::Output {
    tokio::runtime::Builder::new_multi_thread().enable_all().build().unwrap().block_on(future)
}

weft_testkit::dns_contract!(async zone(), run);
