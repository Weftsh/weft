//! The `ComputeProvider` contract: `weft_testkit::compute_provider_contract!(async make(), run)`, where `make` gives
//! `(account, guard)`: an [`Account`] whose token may use the provider, in a region that has its size and floating
//! addresses, with a tag no server of the account carries yet. A stand-in's is `Account::stand_in(provider)`: the
//! token `provider-token`, the region `fra1`, the size `small` and the tag `weft-contract`.
//!
//! Every server a case makes carries the account's tag and is named after it, and every case removes what it made
//! before it ends. What it made is kept in [`Account::made`] as it is made, so the guard of a real account (decision
//! 0125) can remove what a case that failed half-way left.

use std::sync::{Arc, Mutex, PoisonError};

use weft_domain::MachineId;
use weft_ports::{ComputeProvider, FloatingAddress, Machine, NewMachine, ProviderError};

/// An account to run the contract in.
pub struct Account<P> {
    pub provider: P,
    pub token: String,
    pub region: String,
    pub size: String,
    /// On every server a case makes, in its name, and the label of every address.
    pub tag: String,
    made: Arc<Mutex<Made>>,
}

/// Its token is a real account's in a run against the vendor (decision 0125), so it is never shown.
impl<P> std::fmt::Debug for Account<P> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Account")
            .field("region", &self.region)
            .field("size", &self.size)
            .field("tag", &self.tag)
            .finish_non_exhaustive()
    }
}

/// The servers and addresses the cases made in an account, by id, as they made them.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Made {
    pub servers: Vec<MachineId>,
    pub addresses: Vec<String>,
}

impl<P: ComputeProvider> Account<P> {
    pub fn new(provider: P, token: &str, region: &str, size: &str, tag: &str) -> Self {
        let made = Arc::default();
        Self {
            provider,
            token: token.into(),
            region: region.into(),
            size: size.into(),
            tag: tag.into(),
            made,
        }
    }

    /// The account a stand-in or the fake keeps.
    pub fn stand_in(provider: P) -> Self {
        Self::new(provider, "provider-token", "fra1", "small", "weft-contract")
    }

    /// What its cases made, shared with whatever removes it.
    pub fn made(&self) -> Arc<Mutex<Made>> {
        Arc::clone(&self.made)
    }

    fn record(&self, change: impl FnOnce(&mut Made)) {
        change(&mut self.made.lock().unwrap_or_else(PoisonError::into_inner));
    }

    /// A server of the account's own, its `n`th in this case.
    pub async fn create(&self, n: u32, user_data: &str) -> Machine {
        let name = format!("{}-{n}", self.tag);
        let made = self.provider.create(&self.token, &self.machine(&name, user_data)).await.unwrap();
        self.record(|kept| kept.servers.push(made.id.clone()));
        made
    }

    fn machine<'a>(&'a self, name: &'a str, user_data: &'a str) -> NewMachine<'a> {
        NewMachine {
            name,
            region: &self.region,
            size: &self.size,
            user_data,
            tag: &self.tag,
            extra_tags: &[],
        }
    }

    /// An address in the account's region, routed to nothing.
    pub async fn create_address(&self) -> FloatingAddress {
        let made = self.provider.create_address(&self.token, &self.region, &self.tag).await.unwrap();
        self.record(|kept| kept.addresses.push(made.id.clone()));
        made
    }

    /// Removes everything the cases made that is still there: its addresses first, then its servers. Each is
    /// forgotten only once it is gone, so what a removal the provider refused left is still in [`Account::made`].
    pub async fn clean(&self) {
        let Made { servers, addresses } = self.made.lock().unwrap_or_else(PoisonError::into_inner).clone();
        for id in addresses {
            gone(&self.provider.delete_address(&self.token, &id).await);
            self.record(|made| made.addresses.retain(|kept| *kept != id));
        }
        for id in servers {
            gone(&self.provider.destroy(&self.token, &id).await);
            self.record(|made| made.servers.retain(|kept| *kept != id));
        }
    }
}

/// A removal that found nothing to remove is as good as one that removed it.
fn gone(removed: &Result<(), ProviderError>) {
    assert!(matches!(removed, Ok(()) | Err(ProviderError::NotFound(_))), "{removed:?}");
}

fn ids(machines: &[Machine]) -> Vec<&str> {
    machines.iter().map(|m| m.id.as_str()).collect()
}

pub async fn creates_a_server_and_lists_it_by_its_tag(account: &Account<impl ComputeProvider>) {
    let (provider, token, tag) = (&account.provider, account.token.as_str(), account.tag.as_str());
    let made = account.create(1, "#!/bin/bash\necho hi\n").await;
    assert_eq!((made.name.clone(), made.region.as_str()), (format!("{tag}-1"), account.region.as_str()));
    assert_eq!(ids(&provider.list(token, tag).await.unwrap()), [made.id.as_str()]);
    let other = format!("{tag}-someone-else");
    assert!(provider.list(token, &other).await.unwrap().is_empty(), "only servers with the tag");
    account.clean().await;
}

/// A server on a page not read passes for one never made: Weft would forget it, and its owner be billed for it.
pub async fn lists_every_server_over_more_than_one_page(account: &Account<impl ComputeProvider>) {
    let mut made = Vec::new();
    for n in 9..12 {
        made.push(account.create(n, "").await.id);
    }
    let listed = account.provider.list(&account.token, &account.tag).await.unwrap();
    let mut listed: Vec<_> = listed.into_iter().map(|m| m.id).collect();
    listed.sort();
    made.sort();
    assert_eq!(listed, made, "every one, each once");
    account.clean().await;
}

pub async fn destroys_a_server_it_made(account: &Account<impl ComputeProvider>) {
    let (provider, token) = (&account.provider, account.token.as_str());
    let kept = account.create(10, "").await;
    let made = account.create(2, "").await;
    provider.destroy(token, &made.id).await.unwrap();
    let again = provider.destroy(token, &made.id).await;
    assert!(matches!(again, Err(ProviderError::NotFound(_))), "{again:?}");
    let listed = provider.list(token, &account.tag).await.unwrap();
    assert_eq!(ids(&listed), [kept.id.as_str()], "that one alone, asked once or twice");
    account.clean().await;
}

pub async fn refuses_a_wrong_token(account: &Account<impl ComputeProvider>) {
    let (provider, wrong) = (&account.provider, "not-the-token");
    let name = format!("{}-3", account.tag);
    let created = provider.create(wrong, &account.machine(&name, "")).await;
    assert!(matches!(created, Err(ProviderError::Refused(_))), "{created:?}");
    let listed = provider.list(wrong, &account.tag).await;
    assert!(matches!(listed, Err(ProviderError::Refused(_))), "{listed:?}");
    let priced = provider.monthly_price(wrong, &account.region, &account.size).await;
    assert!(matches!(priced, Err(ProviderError::Refused(_))), "{priced:?}");
    let address = provider.create_address(wrong, &account.region, &account.tag).await;
    assert!(matches!(address, Err(ProviderError::Refused(_))), "{address:?}");
    let listed = provider.addresses(wrong).await;
    assert!(matches!(listed, Err(ProviderError::Refused(_))), "{listed:?}");
    let regions = provider.regions(wrong, &account.size).await;
    assert!(matches!(regions, Err(ProviderError::Refused(_))), "{regions:?}");
}

pub async fn names_the_regions_that_offer_its_size(account: &Account<impl ComputeProvider>) {
    let regions = account.provider.regions(&account.token, &account.size).await.unwrap();
    assert!(regions.contains(&account.region), "the account's own region: {regions:?}");
    let named = |r: &String| {
        !r.is_empty() && r.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
    };
    assert!(regions.iter().all(named), "as the provider names them, in lower case: {regions:?}");
    assert!(regions.windows(2).all(|w| w[0] < w[1]), "sorted, each once: {regions:?}");
}

pub async fn makes_an_address_and_routes_it_to_one_server_then_another(
    account: &Account<impl ComputeProvider>,
) {
    let (provider, token) = (&account.provider, account.token.as_str());
    let one = account.create(5, "").await;
    let two = account.create(6, "").await;
    let made = account.create_address().await;
    assert!(!made.id.is_empty() && made.address.is_ipv4(), "{made:?}");
    assert_eq!(made.routed_to, None, "routed to no server yet");
    provider.route_address(token, &made.id, one.id.as_str()).await.unwrap();
    let read = provider.address(token, &made.id).await.unwrap();
    assert_eq!((read.address, read.routed_to.as_deref()), (made.address, Some(one.id.as_str())));
    provider.route_address(token, &made.id, two.id.as_str()).await.unwrap();
    let moved = provider.address(token, &made.id).await.unwrap();
    assert_eq!(moved.routed_to.as_deref(), Some(two.id.as_str()), "from the server it was routed to");
    account.clean().await;
}

/// An address whose answer was lost is billed for nothing until it is found, on whichever page it is, by the name it was
/// to have; a provider that names none says so, so nothing there is taken for Weft's.
pub async fn finds_an_address_by_its_label(account: &Account<impl ComputeProvider>) {
    let mut made = Vec::new();
    for _ in 0..3 {
        made.push(account.create_address().await.id);
    }
    let mut found = Vec::new();
    for address in account.provider.addresses(&account.token).await.unwrap() {
        if made.contains(&address.id) {
            assert!(address.address.is_ipv4() && address.routed_to.is_none(), "{address:?}");
            assert!(address.label.is_none_or(|label| label == account.tag), "as it was named, or not at all");
            found.push(address.id);
        }
    }
    found.sort();
    made.sort();
    assert_eq!(found, made, "every one, each once");
    account.clean().await;
}

pub async fn gives_an_address_back_routed_or_not(account: &Account<impl ComputeProvider>) {
    let (provider, token) = (&account.provider, account.token.as_str());
    let server = account.create(7, "").await;
    let routed = account.create_address().await;
    provider.route_address(token, &routed.id, server.id.as_str()).await.unwrap();
    provider.delete_address(token, &routed.id).await.unwrap();
    let gone = provider.address(token, &routed.id).await;
    assert!(matches!(gone, Err(ProviderError::NotFound(_))), "{gone:?}");
    let again = provider.delete_address(token, &routed.id).await;
    assert!(matches!(again, Err(ProviderError::NotFound(_))), "{again:?}");
    let unrouted = account.create_address().await;
    provider.delete_address(token, &unrouted.id).await.unwrap();
    account.clean().await;
}

pub async fn routes_no_address_to_a_server_it_does_not_have(account: &Account<impl ComputeProvider>) {
    let (provider, token) = (&account.provider, account.token.as_str());
    let made = account.create_address().await;
    let nowhere = provider.route_address(token, &made.id, "999999").await;
    assert!(matches!(nowhere, Err(ProviderError::NotFound(_))), "{nowhere:?}");
    let server = account.create(8, "").await;
    let no_address = provider.route_address(token, "999998", server.id.as_str()).await;
    assert!(matches!(no_address, Err(ProviderError::NotFound(_))), "{no_address:?}");
    let atlantis = provider.create_address(token, "atlantis", &account.tag).await;
    if let Ok(made) = &atlantis {
        account.record(|kept| kept.addresses.push(made.id.clone()));
    }
    assert!(matches!(atlantis, Err(ProviderError::Rejected(_))), "{atlantis:?}");
    account.clean().await;
}

pub async fn says_what_a_server_costs_a_month(account: &Account<impl ComputeProvider>) {
    let price = account.provider.monthly_price(&account.token, &account.region, &account.size).await.unwrap();
    assert!(price.cents > 0, "{price:?}");
    assert!(price.currency.len() == 3 && price.currency.bytes().all(|b| b.is_ascii_uppercase()), "{price:?}");
}

pub async fn has_no_price_in_a_region_it_does_not_have(account: &Account<impl ComputeProvider>) {
    let priced = account.provider.monthly_price(&account.token, "atlantis", &account.size).await;
    assert!(matches!(priced, Err(ProviderError::NotFound(_))), "{priced:?}");
}

pub async fn rejects_a_region_it_does_not_have(account: &Account<impl ComputeProvider>) {
    let name = format!("{}-4", account.tag);
    let nowhere = NewMachine { region: "atlantis", ..account.machine(&name, "") };
    let created = account.provider.create(&account.token, &nowhere).await;
    if let Ok(made) = &created {
        account.record(|kept| kept.servers.push(made.id.clone()));
    }
    assert!(matches!(created, Err(ProviderError::Rejected(_))), "{created:?}");
    account.clean().await;
}

#[macro_export]
macro_rules! compute_provider_contract {
    (async $make:expr, $run:path) => {
        mod compute_provider_contract {
            #[allow(unused_imports)]
            use super::*;
            $crate::__contract_cases!(compute_provider; async $make, $run;
                creates_a_server_and_lists_it_by_its_tag,
                lists_every_server_over_more_than_one_page,
                destroys_a_server_it_made,
                refuses_a_wrong_token,
                rejects_a_region_it_does_not_have,
                says_what_a_server_costs_a_month,
                has_no_price_in_a_region_it_does_not_have,
                names_the_regions_that_offer_its_size,
                makes_an_address_and_routes_it_to_one_server_then_another,
                finds_an_address_by_its_label,
                gives_an_address_back_routed_or_not,
                routes_no_address_to_a_server_it_does_not_have);
        }
    };
}
