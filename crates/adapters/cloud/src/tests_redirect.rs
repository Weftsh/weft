//! Each provider's API is asked on its own host alone, a redirect never followed, and read up to a most (decision 0111).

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
        assert!(listed(DigitalOcean::at(&vendor.url, &Trust::default()), &vendor).await.is_err());
        assert!(listed(Hetzner::at(&vendor.url, &Trust::default()), &vendor).await.is_err());
        assert!(listed(Vultr::at(&vendor.url, &Trust::default()), &vendor).await.is_err());
    });
}

/// The three share one client, and so one most.
#[test]
fn reads_no_more_of_an_answer_without_end_than_its_most() {
    run(async {
        let vendor = weft_testkit::endless::Endless::start();
        assert!(Hetzner::at(&vendor.url, &Trust::default()).list("the-teams-token", "weft").await.is_err());
        vendor.assert_cut_off_at(weft_ports::MOST_ANSWER);
    });
}
