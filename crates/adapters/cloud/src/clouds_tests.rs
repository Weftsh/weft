//! The `ComputeProvider` contract against real accounts, on demand (`.github/workflows/vendors.yml`, decision 0125):
//! DigitalOcean, Hetzner and Vultr, answering for what the stand-ins in `tests.rs` answer for here.
//!
//! ```sh
//! WEFT_HETZNER_TOKEN=... WEFT_HETZNER_REGION=nbg1 WEFT_HETZNER_SIZE=cx22 \
//!   cargo nextest run -p weft-adapter-cloud --features clouds on_real_hetzner
//! ```
//!
//! and the same with `DIGITALOCEAN` (`on_real_digitalocean`) or `VULTR` (`on_real_vultr`): the account's token, a
//! region that has floating addresses, and the provider's smallest size there. Each case makes its servers named
//! and tagged `weft-contract-<16 random hex>` and its addresses labelled so, never `weft`, so it meets no server of
//! Weft's or another case's, and removes them before it ends. Whatever a case that failed half-way left is removed
//! by its guard, which asks again while the provider says a new server is still being made, then destroys any
//! server the provider lists under the case's tag; what even that could not remove it names, for removing by hand.
//! A run spends what about seven of the smallest servers and four addresses cost for a few minutes.

use std::future::Future;
use std::io::Read;

use weft_ports::ComputeProvider;
use weft_testkit::compute_provider::Account;

use super::leftovers::Leftovers;
use super::{DigitalOcean, Hetzner, Vultr};

/// A setting the run needs, which this module's doc comment names.
fn setting(name: &str) -> String {
    let set = std::env::var(name).ok().filter(|value| !value.is_empty());
    set.unwrap_or_else(|| panic!("{name}: see this module's doc comment"))
}

/// A tag no other case and no other run has, from the system's randomness.
fn own_tag() -> String {
    let mut bytes = [0u8; 8];
    std::fs::File::open("/dev/urandom").and_then(|mut random| random.read_exact(&mut bytes)).unwrap();
    let case: String = bytes.iter().map(|byte| format!("{byte:02x}")).collect();
    format!("weft-contract-{case}")
}

/// The account `WEFT_<vendor>_*` names, and the guard that removes what its case left.
fn account<P: ComputeProvider + Clone + Send + 'static>(
    provider: P,
    vendor: &str,
) -> (Account<P>, Leftovers<P>) {
    let token = setting(&format!("WEFT_{vendor}_TOKEN"));
    let (region, size, tag) =
        (setting(&format!("WEFT_{vendor}_REGION")), setting(&format!("WEFT_{vendor}_SIZE")), own_tag());
    let account = Account::new(provider.clone(), &token, &region, &size, &tag);
    let leftovers = Leftovers::new(provider, &token, &tag, account.made());
    (account, leftovers)
}

fn run<F: Future>(future: F) -> F::Output {
    tokio::runtime::Builder::new_multi_thread().enable_all().build().unwrap().block_on(future)
}

mod on_real_digitalocean {
    use super::*;

    async fn make() -> (Account<DigitalOcean>, Leftovers<DigitalOcean>) {
        account(DigitalOcean::default(), "DIGITALOCEAN")
    }

    weft_testkit::compute_provider_contract!(async make(), run);
}

mod on_real_hetzner {
    use super::*;

    async fn make() -> (Account<Hetzner>, Leftovers<Hetzner>) {
        account(Hetzner::default(), "HETZNER")
    }

    weft_testkit::compute_provider_contract!(async make(), run);
}

mod on_real_vultr {
    use super::*;

    async fn make() -> (Account<Vultr>, Leftovers<Vultr>) {
        account(Vultr::default(), "VULTR")
    }

    weft_testkit::compute_provider_contract!(async make(), run);
}
