//! A cloud account in memory: one token, one region (`fra1`), any size, at €4.51 a month unless a test says
//! otherwise, and the servers made in it, with the user data each was given, so a test can say what a server
//! would run on first boot; and the floating addresses made in it, from 95.217.0.50 up (public, as a
//! provider's are, so Weft's names publish them), with where each is routed.

use std::collections::BTreeMap;
use std::sync::Mutex;

use weft_domain::MonthlyPrice;
use weft_ports::{ComputeProvider, FloatingAddress, Machine, NewMachine, ProviderError};

use crate::lock;

#[derive(Debug)]
pub struct FakeCloud {
    token: String,
    /// By id: the server, its tag and its user data.
    machines: Mutex<BTreeMap<String, (Machine, String, String)>>,
    made: Mutex<u64>,
    /// The next create makes its machine and then answers as if the provider could not be reached.
    lose_next: Mutex<bool>,
    /// What a server costs a month, or `None` when the provider will not say.
    price: Mutex<Option<MonthlyPrice>>,
    /// The floating addresses, by id, and how many were ever made.
    addresses: Mutex<(BTreeMap<String, FloatingAddress>, u8)>,
    /// Routing an address fails, as when the provider cannot be reached, until a test says otherwise.
    routing_down: Mutex<bool>,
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
            routing_down: Mutex::new(false),
        }
    }

    /// The floating addresses in the account, by id.
    pub fn addresses(&self) -> Vec<FloatingAddress> {
        lock(&self.addresses).0.values().cloned().collect()
    }

    /// Whether routing an address fails from now on.
    pub fn set_routing_down(&self, down: bool) {
        *lock(&self.routing_down) = down;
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

    /// What the server named `name` runs on its first boot.
    pub fn user_data(&self, name: &str) -> Option<String> {
        lock(&self.machines).values().find(|(m, _, _)| m.name == name).map(|(_, _, data)| data.clone())
    }

    fn check(&self, token: &str) -> Result<(), ProviderError> {
        if token == self.token { Ok(()) } else { Err(ProviderError::Refused("unauthorized".to_owned())) }
    }
}

impl ComputeProvider for FakeCloud {
    async fn create(&self, token: &str, machine: &NewMachine<'_>) -> Result<Machine, ProviderError> {
        self.check(token)?;
        if machine.region != "fra1" {
            return Err(ProviderError::Rejected(format!("no region {}", machine.region)));
        }
        let mut made = lock(&self.made);
        *made += 1;
        let id = format!("{}", 1000 + *made);
        let server = Machine {
            id: id.clone(),
            name: machine.name.to_owned(),
            region: machine.region.to_owned(),
            ipv4: Some(format!("203.0.113.{}", *made % 250)),
        };
        let kept = (server.clone(), machine.tag.to_owned(), machine.user_data.to_owned());
        lock(&self.machines).insert(id, kept);
        if std::mem::take(&mut *lock(&self.lose_next)) {
            return Err(ProviderError::Unavailable("the request timed out".to_owned()));
        }
        Ok(server)
    }

    async fn list(&self, token: &str, tag: &str) -> Result<Vec<Machine>, ProviderError> {
        self.check(token)?;
        Ok(lock(&self.machines).values().filter(|(_, t, _)| t == tag).map(|(m, _, _)| m.clone()).collect())
    }

    async fn destroy(&self, token: &str, id: &str) -> Result<(), ProviderError> {
        self.check(token)?;
        lock(&self.machines).remove(id).ok_or_else(|| ProviderError::NotFound(id.to_owned()))?;
        // An address routed to a server that is gone is routed nowhere.
        let mut addresses = lock(&self.addresses);
        addresses
            .0
            .values_mut()
            .filter(|a| a.routed_to.as_deref() == Some(id))
            .for_each(|a| a.routed_to = None);
        Ok(())
    }

    async fn monthly_price(
        &self,
        token: &str,
        region: &str,
        _size: &str,
    ) -> Result<MonthlyPrice, ProviderError> {
        self.check(token)?;
        if region != "fra1" {
            return Err(ProviderError::NotFound(format!("no region {region}")));
        }
        lock(&self.price).clone().ok_or_else(|| ProviderError::Unavailable("no prices just now".to_owned()))
    }

    async fn create_address(
        &self,
        token: &str,
        region: &str,
        _label: &str,
    ) -> Result<FloatingAddress, ProviderError> {
        self.check(token)?;
        if region != "fra1" {
            return Err(ProviderError::Rejected(format!("no region {region}")));
        }
        let mut addresses = lock(&self.addresses);
        addresses.1 = addresses.1.saturating_add(1);
        let made = addresses.1;
        let address = FloatingAddress {
            id: format!("ip-{made}"),
            address: core::net::IpAddr::from([95, 217, 0, 49_u8.saturating_add(made)]),
            routed_to: None,
        };
        addresses.0.insert(address.id.clone(), address.clone());
        Ok(address)
    }

    async fn address(&self, token: &str, id: &str) -> Result<FloatingAddress, ProviderError> {
        self.check(token)?;
        lock(&self.addresses).0.get(id).cloned().ok_or_else(|| ProviderError::NotFound(id.to_owned()))
    }

    async fn route_address(&self, token: &str, id: &str, machine: &str) -> Result<(), ProviderError> {
        self.check(token)?;
        if *lock(&self.routing_down) {
            return Err(ProviderError::Unavailable("the request timed out".to_owned()));
        }
        if !lock(&self.machines).contains_key(machine) {
            return Err(ProviderError::NotFound(machine.to_owned()));
        }
        let mut addresses = lock(&self.addresses);
        let address = addresses.0.get_mut(id).ok_or_else(|| ProviderError::NotFound(id.to_owned()))?;
        address.routed_to = Some(machine.to_owned());
        Ok(())
    }

    async fn delete_address(&self, token: &str, id: &str) -> Result<(), ProviderError> {
        self.check(token)?;
        lock(&self.addresses).0.remove(id).map(|_| ()).ok_or_else(|| ProviderError::NotFound(id.to_owned()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn make() -> (weft_testkit::compute_provider::Account<FakeCloud>, ()) {
        (weft_testkit::compute_provider::Account::stand_in(FakeCloud::for_token("provider-token")), ())
    }

    weft_testkit::compute_provider_contract!(async make(), weft_testkit::block_on);
}
