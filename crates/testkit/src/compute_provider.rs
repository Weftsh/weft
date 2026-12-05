//! The `ComputeProvider` contract: `weft_testkit::compute_provider_contract!(async make(), run)`, where
//! `make` gives `(provider, guard)` for an account the token `provider-token` may use, in the region `fra1`
//! with the size `small`, holding no servers yet, which prices that size there.

use weft_ports::{ComputeProvider, NewMachine, ProviderError};

const TOKEN: &str = "provider-token";

fn machine<'a>(name: &'a str, user_data: &'a str) -> NewMachine<'a> {
    NewMachine { name, region: "fra1", size: "small", user_data, tag: "weft" }
}

pub async fn creates_a_server_and_lists_it_by_its_tag(provider: &impl ComputeProvider) {
    let made = provider.create(TOKEN, &machine("weft-srv-1", "#!/bin/bash\necho hi\n")).await.unwrap();
    assert_eq!((made.name.as_str(), made.region.as_str()), ("weft-srv-1", "fra1"));
    assert!(!made.id.is_empty());
    let listed = provider.list(TOKEN, "weft").await.unwrap();
    assert_eq!(listed.iter().map(|m| m.id.as_str()).collect::<Vec<_>>(), [made.id.as_str()]);
    assert!(provider.list(TOKEN, "someone-else").await.unwrap().is_empty(), "only servers with the tag");
}

pub async fn destroys_a_server_it_made(provider: &impl ComputeProvider) {
    let made = provider.create(TOKEN, &machine("weft-srv-2", "")).await.unwrap();
    provider.destroy(TOKEN, &made.id).await.unwrap();
    assert!(provider.list(TOKEN, "weft").await.unwrap().is_empty());
    let again = provider.destroy(TOKEN, &made.id).await;
    assert!(matches!(again, Err(ProviderError::NotFound(_))), "{again:?}");
}

pub async fn refuses_a_wrong_token(provider: &impl ComputeProvider) {
    let created = provider.create("not-the-token", &machine("weft-srv-3", "")).await;
    assert!(matches!(created, Err(ProviderError::Refused(_))), "{created:?}");
    let listed = provider.list("not-the-token", "weft").await;
    assert!(matches!(listed, Err(ProviderError::Refused(_))), "{listed:?}");
    let priced = provider.monthly_price("not-the-token", "fra1", "small").await;
    assert!(matches!(priced, Err(ProviderError::Refused(_))), "{priced:?}");
}

pub async fn says_what_a_server_costs_a_month(provider: &impl ComputeProvider) {
    let price = provider.monthly_price(TOKEN, "fra1", "small").await.unwrap();
    assert!(price.cents > 0, "{price:?}");
    assert!(price.currency.len() == 3 && price.currency.bytes().all(|b| b.is_ascii_uppercase()), "{price:?}");
}

pub async fn has_no_price_in_a_region_it_does_not_have(provider: &impl ComputeProvider) {
    let priced = provider.monthly_price(TOKEN, "atlantis", "small").await;
    assert!(matches!(priced, Err(ProviderError::NotFound(_))), "{priced:?}");
}

pub async fn rejects_a_region_it_does_not_have(provider: &impl ComputeProvider) {
    let nowhere = NewMachine { region: "atlantis", ..machine("weft-srv-4", "") };
    let created = provider.create(TOKEN, &nowhere).await;
    assert!(matches!(created, Err(ProviderError::Rejected(_))), "{created:?}");
}

#[macro_export]
macro_rules! compute_provider_contract {
    (async $make:expr, $run:path) => {
        mod compute_provider_contract {
            #[allow(unused_imports)]
            use super::*;
            $crate::__contract_cases!(compute_provider; async $make, $run;
                creates_a_server_and_lists_it_by_its_tag,
                destroys_a_server_it_made,
                refuses_a_wrong_token,
                rejects_a_region_it_does_not_have,
                says_what_a_server_costs_a_month,
                has_no_price_in_a_region_it_does_not_have);
        }
    };
}
