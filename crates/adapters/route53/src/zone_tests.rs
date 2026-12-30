//! The `Dns` contract against a real Route 53 hosted zone, on demand (`.github/workflows/vendors.yml`, decision
//! 0125), answering for what the stand-in in `stand_in.rs` answers for here.
//!
//! ```sh
//! WEFT_ROUTE53_ACCESS_KEY_ID=... WEFT_ROUTE53_SECRET_ACCESS_KEY=... WEFT_ROUTE53_DOMAIN=weft-contract.example.com \
//!   cargo nextest run -p weft-adapter-route53 --features route53 --test-threads 1 zone_tests
//! ```
//!
//! The key is what an operator gives the control plane: `route53:ListHostedZonesByName`,
//! `route53:ListResourceRecordSets` and `route53:ChangeResourceRecordSets` on the public zone that holds the domain,
//! and nothing more. Each case publishes under a domain of its own beneath `WEFT_ROUTE53_DOMAIN`, made from the
//! system's randomness and given to the adapter as Weft's only domain, so the case lists and changes nothing else
//! in the zone; its guard removes what it published there, however it ended, and names in the log what it could not.

use weft_reach::Trust;
use weft_testkit::dns::{Domain, Leftovers};
use weft_testkit::real::{random_hex, setting};

use super::{Credentials, Route53};

async fn zone() -> (Domain<Route53>, Leftovers<Route53>) {
    let name = format!("c{}.{}", random_hex(8), setting("WEFT_ROUTE53_DOMAIN").trim_matches('.'));
    let key = Credentials {
        access_key_id: setting("WEFT_ROUTE53_ACCESS_KEY_ID"),
        secret_access_key: setting("WEFT_ROUTE53_SECRET_ACCESS_KEY"),
        session_token: None,
    };
    let domain = Domain::new(Route53::new(key, &[&name], &Trust::default()), &name.to_lowercase());
    let guard = Leftovers::new(&domain, run);
    (domain, guard)
}

fn run<F: std::future::Future>(future: F) -> F::Output {
    tokio::runtime::Builder::new_multi_thread().enable_all().build().unwrap().block_on(future)
}

weft_testkit::dns_contract!(async zone(), run);
