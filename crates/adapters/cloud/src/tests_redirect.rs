//! Each provider's API is asked on its own host alone: a redirect is never followed (decision 0111).

use weft_testkit::redirect::Redirecting;

use super::*;

async fn listed(
    provider: impl ComputeProvider,
    vendor: &Redirecting,
) -> Result<Vec<weft_ports::Machine>, ProviderError> {
    let listed = provider.list("the-teams-token", "weft").await;
    vendor.assert_nothing_followed();
    listed
}

#[test]
fn never_follows_a_redirect_off_a_providers_host() {
    run(async {
        let vendor = Redirecting::start();
        assert!(listed(DigitalOcean::at(&vendor.url), &vendor).await.is_err());
        assert!(listed(Hetzner::at(&vendor.url), &vendor).await.is_err());
        assert!(listed(Vultr::at(&vendor.url), &vendor).await.is_err());
    });
}
