//! A provider lets go of a connection nothing was asked on for a while, and may do so just as the next call arrives:
//! whoever removes a server then reads "Connection reset by peer", and nobody knows whether the server is gone.

use weft_testkit::closing::Closing;

use super::*;

/// What each provider answers every call here with: a list of no servers, by each one's name for them.
const NONE: &str = r#"{"servers":[],"droplets":[],"instances":[]}"#;

/// A read, then calls that change something, each after the provider let go of the connection of the one before.
async fn asks(provider: impl ComputeProvider, vendor: &Closing, address: &str) {
    provider.list("the-teams-token", "weft").await.expect("the list");
    provider.destroy("the-teams-token", &MachineId::parse("7").unwrap()).await.expect("the server's removal");
    provider.delete_address("the-teams-token", address).await.expect("the address's removal");
    let arrived = vendor.arrived();
    let removals = arrived.iter().filter(|call| call.starts_with("DELETE ")).count();
    assert_eq!((arrived.len(), removals), (3, 2), "each call arrived once: {arrived:?}");
}

#[test]
fn asks_on_no_connection_the_provider_may_be_closing() {
    run(async {
        let vendor = Closing::after(1, NONE);
        asks(Hetzner::at(&vendor.url, &Trust::default()), &vendor, "8").await;
        let vendor = Closing::after(1, NONE);
        asks(DigitalOcean::at(&vendor.url, &Trust::default()), &vendor, "192.0.2.8").await;
        let vendor = Closing::after(1, NONE);
        asks(Vultr::at(&vendor.url, &Trust::default()), &vendor, "8").await;
    });
}

/// A call that was lost may have been done: made again by itself, it would make a second server, or remove one twice.
#[test]
fn a_call_lost_on_the_way_is_not_sent_again() {
    run(async {
        let vendor = Closing::after(0, NONE);
        let hetzner = Hetzner::at(&vendor.url, &Trust::default());
        let removed = hetzner.destroy("the-teams-token", &MachineId::parse("7").unwrap()).await;
        assert!(matches!(removed, Err(ProviderError::Unavailable(_))), "{removed:?}");
        let machine = NewMachine {
            name: "one",
            region: "fsn1",
            size: "cx22",
            user_data: "#cloud-config",
            tag: "weft",
            extra_tags: &[],
        };
        let made = hetzner.create("the-teams-token", &machine).await;
        assert!(matches!(made, Err(ProviderError::Unavailable(_))), "{made:?}");
        assert_eq!(vendor.arrived(), ["DELETE /v1/servers/7", "POST /v1/servers"]);
    });
}
