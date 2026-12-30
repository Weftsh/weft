//! The `Dns` contract against a real Cloudflare zone, on demand (`.github/workflows/vendors.yml`, decision 0125),
//! answering for what the stand-in in `stand_in.rs` answers for here.
//!
//! ```sh
//! WEFT_CLOUDFLARE_TOKEN=... WEFT_CLOUDFLARE_DOMAIN=weft-contract.example.com \
//!   cargo nextest run -p weft-adapter-cloudflare --features cloudflare --test-threads 1 zone_tests
//! ```
//!
//! The token is what an operator gives the control plane: Zone → DNS → Edit on the zone that holds the domain, and
//! nothing more. Each case publishes under a domain of its own beneath `WEFT_CLOUDFLARE_DOMAIN`, made from the
//! system's randomness and given to the adapter as Weft's only domain, so the case lists and changes nothing else
//! in the zone; its guard removes what it published there, however it ended, and names in the log what it could not.

use weft_reach::Trust;
use weft_testkit::dns::{Domain, Leftovers};
use weft_testkit::real::{random_hex, setting};

use super::Cloudflare;

async fn zone() -> (Domain<Cloudflare>, Leftovers<Cloudflare>) {
    let name = format!("c{}.{}", random_hex(8), setting("WEFT_CLOUDFLARE_DOMAIN").trim_matches('.'));
    let domain = Domain::new(
        Cloudflare::new(&setting("WEFT_CLOUDFLARE_TOKEN"), &[&name], &Trust::default()),
        &name.to_lowercase(),
    );
    let guard = Leftovers::new(&domain, run);
    (domain, guard)
}

fn run<F: std::future::Future>(future: F) -> F::Output {
    tokio::runtime::Builder::new_multi_thread().enable_all().build().unwrap().block_on(future)
}

weft_testkit::dns_contract!(async zone(), run);
