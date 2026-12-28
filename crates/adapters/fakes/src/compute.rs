//! A cloud account in memory: one token, any size in one region (`fra1`) unless a test names the regions that
//! offer a size ([`FakeCloud::offering`]), at €4.51 a month unless a test says otherwise, and the servers made in it, with the user data each was given, so a test can say what a server
//! would run on first boot; and the floating addresses made in it, from 95.217.0.50 up (public, as a
//! provider's are, so Weft's names publish them), with where each is routed.

use std::collections::BTreeMap;
use std::sync::Mutex;

use weft_domain::{MachineId, MonthlyPrice};
use weft_ports::{ComputeProvider, FloatingAddress, Machine, NewMachine, OfferedSize, ProviderError};

use crate::lock;

#[path = "compute_faults.rs"]
mod faults;

/// One server the fake made: what list returns, the tags create attached, and its cloud-init.
#[derive(Debug, Clone)]
struct Kept {
    machine: Machine,
    tags: Vec<String>,
    user_data: String,
}

/// The floating addresses, by id, each with the region it was made in, how many were ever made, and how often each was
/// asked for and asked to be moved.
#[derive(Debug, Default)]
struct Addresses {
    kept: BTreeMap<String, (FloatingAddress, String)>,
    made: u8,
    asked: BTreeMap<String, (u32, u32)>,
}

#[derive(Debug)]
pub struct FakeCloud {
    token: String,
    /// By id: every server made in the account.
    machines: Mutex<BTreeMap<MachineId, Kept>>,
    made: Mutex<u64>,
    /// The next create makes its machine and then answers as if the provider could not be reached.
    lose_next: Mutex<bool>,
    /// What a server costs a month, or `None` when the provider will not say.
    price: Mutex<Option<MonthlyPrice>>,
    addresses: Mutex<Addresses>,
    /// The regions that offer a size, by size; any other size is offered in `fra1` alone.
    offered: BTreeMap<String, Vec<String>>,
    /// The sizes it describes when asked what it offers in a region, besides those named by `offering`.
    described: Vec<OfferedSize>,
    /// How often it was asked what it offers in a region.
    asked_sizes: Mutex<u32>,
    /// The size each server was made of, by its name.
    sizes_made: Mutex<BTreeMap<String, String>>,
    faults: Mutex<faults::Faults>,
}

impl FakeCloud {
    /// An account that `token` may use.
    pub fn for_token(token: &str) -> Self {
        Self {
            token: token.to_owned(),
            machines: Mutex::default(),
            made: Mutex::new(0),
            lose_next: Mutex::new(false),
            price: Mutex::new(MonthlyPrice::from_decimal("4.51", "EUR")),
            addresses: Mutex::default(),
            offered: BTreeMap::new(),
            described: Vec::new(),
            asked_sizes: Mutex::default(),
            sizes_made: Mutex::default(),
            faults: Mutex::default(),
        }
    }

    /// The account describes `sizes` when asked what it offers in a region: each is offered where `offering` says,
    /// or in `fra1` alone.
    #[must_use]
    pub fn describing(mut self, sizes: Vec<OfferedSize>) -> Self {
        self.described = sizes;
        self
    }

    /// The account offers `size` in `regions` alone, as a provider offers each size where it has it.
    #[must_use]
    pub fn offering(mut self, size: &str, regions: &[&str]) -> Self {
        let mut regions: Vec<String> = regions.iter().map(|r| (*r).to_owned()).collect();
        regions.sort();
        regions.dedup();
        self.offered.insert(size.to_owned(), regions);
        self
    }

    fn regions_for(&self, size: &str) -> Vec<String> {
        self.offered.get(size).cloned().unwrap_or_else(|| vec!["fra1".to_owned()])
    }

    /// Whether `region` has `size`, or, for an address, any size at all.
    fn offers(&self, region: &str, size: Option<&str>) -> bool {
        match size {
            Some(size) => self.regions_for(size).iter().any(|r| r == region),
            None => region == "fra1" || self.offered.values().flatten().any(|r| r == region),
        }
    }

    /// The floating addresses in the account, by id.
    pub fn addresses(&self) -> Vec<FloatingAddress> {
        lock(&self.addresses).kept.values().map(|(address, _)| address.clone()).collect()
    }

    /// How often it was asked where the address `id` is, and how often to move it.
    pub fn asked_of_address(&self, id: &str) -> (u32, u32) {
        lock(&self.addresses).asked.get(id).copied().unwrap_or_default()
    }

    /// The next server is made, but the answer saying so is lost, as when the call times out after the provider
    /// has acted.
    pub fn lose_next_answer(&self) {
        *lock(&self.lose_next) = true;
    }

    /// What every server costs a month from now on; `None` when the provider will not say (it cannot be reached
    /// for its prices).
    pub fn set_price(&self, price: Option<MonthlyPrice>) {
        *lock(&self.price) = price;
    }

    /// How often it was asked what sizes it offers.
    pub fn asked_for_sizes(&self) -> u32 {
        *lock(&self.asked_sizes)
    }

    /// The size the server named `name` was made of.
    pub fn size_made(&self, name: &str) -> Option<String> {
        lock(&self.sizes_made).get(name).cloned()
    }

    /// What the server named `name` runs on its first boot.
    pub fn user_data(&self, name: &str) -> Option<String> {
        lock(&self.machines).values().find(|k| k.machine.name == name).map(|k| k.user_data.clone())
    }

    /// The tags the server named `name` was created with.
    pub fn tags_of(&self, name: &str) -> Option<Vec<String>> {
        lock(&self.machines).values().find(|k| k.machine.name == name).map(|k| k.tags.clone())
    }
}

impl ComputeProvider for FakeCloud {
    async fn create(&self, token: &str, machine: &NewMachine<'_>) -> Result<Machine, ProviderError> {
        self.check(token)?;
        if !self.offers(machine.region, Some(machine.size)) {
            return Err(ProviderError::Rejected(format!("no region {}", machine.region)));
        }
        let mut made = lock(&self.made);
        *made += 1;
        let id = MachineId::parse(&format!("{}", 1000 + *made))
            .map_err(|e| ProviderError::Unavailable(e.to_string()))?;
        let server = Machine {
            id: id.clone(),
            name: machine.name.to_owned(),
            region: machine.region.to_owned(),
            ipv4: Some(format!("203.0.113.{}", *made % 250)),
        };
        let mut tags = Vec::with_capacity(1 + machine.extra_tags.len());
        tags.push(machine.tag.to_owned());
        tags.extend(machine.extra_tags.iter().map(|t| (*t).to_owned()));
        let kept = Kept { machine: server.clone(), tags, user_data: machine.user_data.to_owned() };
        lock(&self.sizes_made).insert(machine.name.to_owned(), machine.size.to_owned());
        lock(&self.machines).insert(id, kept);
        if std::mem::take(&mut *lock(&self.lose_next)) {
            return Err(ProviderError::Unavailable("the request timed out".to_owned()));
        }
        Ok(server)
    }

    async fn list(&self, token: &str, tag: &str) -> Result<Vec<Machine>, ProviderError> {
        self.check(token)?;
        self.answers().await;
        let left_out = self.left_out();
        Ok(lock(&self.machines)
            .values()
            .filter(|k| k.tags.iter().any(|t| t == tag) && left_out.as_ref() != Some(&k.machine.name))
            .map(|k| k.machine.clone())
            .collect())
    }

    async fn destroy(&self, token: &str, id: &MachineId) -> Result<(), ProviderError> {
        self.check(token)?;
        self.answers().await;
        let name = lock(&self.machines).get(id).map(|kept| kept.machine.name.clone());
        self.lets_go_of(&name.ok_or_else(|| ProviderError::NotFound(id.to_string()))?)?;
        lock(&self.machines).remove(id);
        // An address routed to a server that is gone is routed nowhere.
        let mut addresses = lock(&self.addresses);
        let routed = addresses.kept.values_mut().map(|(address, _)| address);
        routed.filter(|a| a.routed_to.as_deref() == Some(id.as_str())).for_each(|a| a.routed_to = None);
        Ok(())
    }

    async fn monthly_price(
        &self,
        token: &str,
        region: &str,
        size: &str,
    ) -> Result<MonthlyPrice, ProviderError> {
        self.check(token)?;
        if !self.offers(region, Some(size)) {
            return Err(ProviderError::NotFound(format!("no region {region}")));
        }
        lock(&self.price).clone().ok_or_else(|| ProviderError::Unavailable("no prices just now".to_owned()))
    }

    async fn regions(&self, token: &str, size: &str) -> Result<Vec<String>, ProviderError> {
        self.check(token)?;
        Ok(self.regions_for(size))
    }

    async fn sizes(&self, token: &str, region: &str) -> Result<Vec<OfferedSize>, ProviderError> {
        *lock(&self.asked_sizes) += 1;
        self.check(token)?;
        let price = lock(&self.price).clone();
        let mut names: Vec<String> = self.described.iter().map(|s| s.slug.clone()).collect();
        names.extend(self.offered.keys().cloned());
        for default in ["cx22", "s-2vcpu-4gb", "vc2-2c-4gb", "small"] {
            names.push(default.to_owned());
        }
        names.sort();
        names.dedup();
        let mut offered: Vec<OfferedSize> = names
            .into_iter()
            .filter(|name| self.offers(region, Some(name)))
            .map(|name| {
                self.described.iter().find(|s| s.slug == name).cloned().unwrap_or(OfferedSize {
                    slug: name,
                    vcpus: 2,
                    memory_mb: 4096,
                    disk_gb: 40,
                    price: price.clone(),
                })
            })
            .collect();
        offered.sort_by(|a, b| (a.memory_mb, a.vcpus, &a.slug).cmp(&(b.memory_mb, b.vcpus, &b.slug)));
        Ok(offered)
    }

    async fn create_address(
        &self,
        token: &str,
        region: &str,
        label: &str,
    ) -> Result<FloatingAddress, ProviderError> {
        self.check(token)?;
        if !self.offers(region, None) {
            return Err(ProviderError::Rejected(format!("no region {region}")));
        }
        let mut addresses = lock(&self.addresses);
        addresses.made = addresses.made.saturating_add(1);
        let made = addresses.made;
        let address = FloatingAddress {
            id: format!("ip-{made}"),
            address: core::net::IpAddr::from([95, 217, 0, 49_u8.saturating_add(made)]),
            routed_to: None,
            label: self.names_addresses().then(|| label.to_owned()),
        };
        addresses.kept.insert(address.id.clone(), (address.clone(), region.to_owned()));
        self.answers_for_an_address()?;
        Ok(address)
    }

    async fn addresses(&self, token: &str) -> Result<Vec<FloatingAddress>, ProviderError> {
        self.check(token)?;
        Ok(self.addresses())
    }

    async fn address(&self, token: &str, id: &str) -> Result<FloatingAddress, ProviderError> {
        self.check(token)?;
        lock(&self.addresses).asked.entry(id.to_owned()).or_default().0 += 1;
        self.says_where()?;
        let found = lock(&self.addresses).kept.get(id).map(|(address, _)| address.clone());
        self.answers_for(id).await;
        found.ok_or_else(|| ProviderError::NotFound(id.to_owned()))
    }

    async fn route_address(&self, token: &str, id: &str, machine: &str) -> Result<(), ProviderError> {
        self.check(token)?;
        lock(&self.addresses).asked.entry(id.to_owned()).or_default().1 += 1;
        self.routes()?;
        let made = lock(&self.machines);
        let server =
            made.iter().find(|(made, _)| made.as_str() == machine).map(|(_, kept)| &kept.machine.region);
        let server = server.cloned().ok_or_else(|| ProviderError::NotFound(machine.to_owned()))?;
        drop(made);
        let mut addresses = lock(&self.addresses);
        let (address, region) =
            addresses.kept.get_mut(id).ok_or_else(|| ProviderError::NotFound(id.to_owned()))?;
        if *region != server {
            return Err(ProviderError::Rejected(format!("{id} is in {region}, and {machine} in {server}")));
        }
        if self.begins_to_move(id, machine)? {
            return Ok(());
        }
        address.routed_to = Some(machine.to_owned());
        self.answers_for_a_move()
    }

    async fn delete_address(&self, token: &str, id: &str) -> Result<(), ProviderError> {
        self.check(token)?;
        self.takes_back_addresses()?;
        let gone = lock(&self.addresses).kept.remove(id);
        gone.map(|_| ()).ok_or_else(|| ProviderError::NotFound(id.to_owned()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn make() -> (weft_testkit::compute_provider::Account<FakeCloud>, ()) {
        (weft_testkit::compute_provider::Account::stand_in(FakeCloud::for_token("provider-token")), ())
    }

    weft_testkit::compute_provider_contract!(async make(), weft_testkit::block_on);

    #[test]
    fn offers_a_size_only_where_a_test_says() {
        let cloud = FakeCloud::for_token("t").offering("cx22", &["nbg1", "fsn1", "nbg1"]);
        weft_testkit::block_on(async {
            assert_eq!(cloud.regions("t", "cx22").await.unwrap(), ["fsn1", "nbg1"]);
            assert_eq!(
                cloud.regions("t", "other").await.unwrap(),
                ["fra1"],
                "any other size where it always was"
            );
            let machine = |region| NewMachine {
                name: "n",
                region,
                size: "cx22",
                user_data: "",
                tag: "weft",
                extra_tags: &[],
            };
            let refused = cloud.create("t", &machine("fra1")).await;
            assert!(matches!(refused, Err(ProviderError::Rejected(_))), "{refused:?}");
            assert_eq!(cloud.create("t", &machine("fsn1")).await.unwrap().region, "fsn1");
            let unpriced = cloud.monthly_price("t", "fra1", "cx22").await;
            assert!(matches!(unpriced, Err(ProviderError::NotFound(_))), "{unpriced:?}");
            assert!(cloud.create_address("t", "nbg1", "edge").await.is_ok(), "an address where any size is");
            let nowhere = cloud.create_address("t", "ams3", "edge").await;
            assert!(matches!(nowhere, Err(ProviderError::Rejected(_))), "{nowhere:?}");
        });
    }
}
