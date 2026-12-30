//! The cloud providers as the control plane holds them: whichever adapter each kind was given, behind one
//! object-safe trait. What a call borrows is copied, so the boxed future borrows the provider alone.

use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

use weft_adapter_postgres::without_a_place;
use weft_domain::{CloudKind, MachineId, MonthlyPrice};
use weft_ports::{ComputeProvider, FloatingAddress, Machine, NewMachine, ProviderError};
use weft_reach::Trust;

type Pending<'a, T> = Pin<Box<dyn Future<Output = Result<T, ProviderError>> + Send + 'a>>;

/// A server to create, everything owned.
struct Owned {
    token: String,
    name: String,
    region: String,
    size: String,
    user_data: String,
    tag: String,
    extra_tags: Vec<String>,
}

trait RunCompute: Send + Sync {
    fn create_owned(&self, new: Owned) -> Pending<'_, Machine>;
    fn list_owned(&self, token: String, tag: String) -> Pending<'_, Vec<Machine>>;
    fn destroy_owned(&self, token: String, id: MachineId) -> Pending<'_, ()>;
    fn price_owned(&self, token: String, region: String, size: String) -> Pending<'_, MonthlyPrice>;
    fn regions_owned(&self, token: String, size: String) -> Pending<'_, Vec<String>>;
    fn sizes_owned(&self, token: String, region: String) -> Pending<'_, Vec<weft_ports::OfferedSize>>;
    fn create_address_owned(
        &self,
        token: String,
        region: String,
        label: String,
    ) -> Pending<'_, FloatingAddress>;
    fn addresses_owned(&self, token: String) -> Pending<'_, Vec<FloatingAddress>>;
    fn address_owned(&self, token: String, id: String) -> Pending<'_, FloatingAddress>;
    fn route_owned(&self, token: String, id: String, machine: String) -> Pending<'_, ()>;
    fn delete_address_owned(&self, token: String, id: String) -> Pending<'_, ()>;
}

impl<T: ComputeProvider> RunCompute for T {
    fn create_owned(&self, new: Owned) -> Pending<'_, Machine> {
        Box::pin(async move {
            let extra: Vec<&str> = new.extra_tags.iter().map(String::as_str).collect();
            let machine = NewMachine {
                name: &new.name,
                region: &new.region,
                size: &new.size,
                user_data: &new.user_data,
                tag: &new.tag,
                extra_tags: &extra,
            };
            self.create(&new.token, &machine).await
        })
    }

    fn list_owned(&self, token: String, tag: String) -> Pending<'_, Vec<Machine>> {
        Box::pin(async move { self.list(&token, &tag).await })
    }

    fn destroy_owned(&self, token: String, id: MachineId) -> Pending<'_, ()> {
        Box::pin(async move { self.destroy(&token, &id).await })
    }

    fn price_owned(&self, token: String, region: String, size: String) -> Pending<'_, MonthlyPrice> {
        Box::pin(async move { self.monthly_price(&token, &region, &size).await })
    }

    fn regions_owned(&self, token: String, size: String) -> Pending<'_, Vec<String>> {
        Box::pin(async move { self.regions(&token, &size).await })
    }

    fn sizes_owned(&self, token: String, region: String) -> Pending<'_, Vec<weft_ports::OfferedSize>> {
        Box::pin(async move { self.sizes(&token, &region).await })
    }

    fn create_address_owned(
        &self,
        token: String,
        region: String,
        label: String,
    ) -> Pending<'_, FloatingAddress> {
        Box::pin(async move { self.create_address(&token, &region, &label).await })
    }

    fn addresses_owned(&self, token: String) -> Pending<'_, Vec<FloatingAddress>> {
        Box::pin(async move { self.addresses(&token).await })
    }

    fn address_owned(&self, token: String, id: String) -> Pending<'_, FloatingAddress> {
        Box::pin(async move { self.address(&token, &id).await })
    }

    fn route_owned(&self, token: String, id: String, machine: String) -> Pending<'_, ()> {
        Box::pin(async move { self.route_address(&token, &id, &machine).await })
    }

    fn delete_address_owned(&self, token: String, id: String) -> Pending<'_, ()> {
        Box::pin(async move { self.delete_address(&token, &id).await })
    }
}

/// One provider, shared by every request. Whoever asks it holds none of the database's connections until it has answered
/// (decision 1288).
#[derive(Clone)]
pub(crate) struct Cloud(Arc<dyn RunCompute>);

impl Cloud {
    pub(crate) fn new(provider: impl ComputeProvider + 'static) -> Self {
        Self(Arc::new(provider))
    }
}

impl std::fmt::Debug for Cloud {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Cloud").finish_non_exhaustive()
    }
}

impl ComputeProvider for Cloud {
    fn create(
        &self,
        token: &str,
        machine: &NewMachine<'_>,
    ) -> impl Future<Output = Result<Machine, ProviderError>> + Send {
        without_a_place(self.0.create_owned(Owned {
            token: token.to_owned(),
            name: machine.name.to_owned(),
            region: machine.region.to_owned(),
            size: machine.size.to_owned(),
            user_data: machine.user_data.to_owned(),
            tag: machine.tag.to_owned(),
            extra_tags: machine.extra_tags.iter().map(|t| (*t).to_owned()).collect(),
        }))
    }

    fn list(
        &self,
        token: &str,
        tag: &str,
    ) -> impl Future<Output = Result<Vec<Machine>, ProviderError>> + Send {
        without_a_place(self.0.list_owned(token.to_owned(), tag.to_owned()))
    }

    fn destroy(&self, token: &str, id: &MachineId) -> impl Future<Output = Result<(), ProviderError>> + Send {
        without_a_place(self.0.destroy_owned(token.to_owned(), id.clone()))
    }

    fn monthly_price(
        &self,
        token: &str,
        region: &str,
        size: &str,
    ) -> impl Future<Output = Result<MonthlyPrice, ProviderError>> + Send {
        without_a_place(self.0.price_owned(token.to_owned(), region.to_owned(), size.to_owned()))
    }

    fn regions(
        &self,
        token: &str,
        size: &str,
    ) -> impl Future<Output = Result<Vec<String>, ProviderError>> + Send {
        without_a_place(self.0.regions_owned(token.to_owned(), size.to_owned()))
    }

    fn sizes(
        &self,
        token: &str,
        region: &str,
    ) -> impl Future<Output = Result<Vec<weft_ports::OfferedSize>, ProviderError>> + Send {
        without_a_place(self.0.sizes_owned(token.to_owned(), region.to_owned()))
    }

    fn create_address(
        &self,
        token: &str,
        region: &str,
        label: &str,
    ) -> impl Future<Output = Result<FloatingAddress, ProviderError>> + Send {
        without_a_place(self.0.create_address_owned(token.to_owned(), region.to_owned(), label.to_owned()))
    }

    fn addresses(
        &self,
        token: &str,
    ) -> impl Future<Output = Result<Vec<FloatingAddress>, ProviderError>> + Send {
        without_a_place(self.0.addresses_owned(token.to_owned()))
    }

    fn address(
        &self,
        token: &str,
        id: &str,
    ) -> impl Future<Output = Result<FloatingAddress, ProviderError>> + Send {
        without_a_place(self.0.address_owned(token.to_owned(), id.to_owned()))
    }

    fn route_address(
        &self,
        token: &str,
        id: &str,
        machine: &str,
    ) -> impl Future<Output = Result<(), ProviderError>> + Send {
        without_a_place(self.0.route_owned(token.to_owned(), id.to_owned(), machine.to_owned()))
    }

    fn delete_address(
        &self,
        token: &str,
        id: &str,
    ) -> impl Future<Output = Result<(), ProviderError>> + Send {
        without_a_place(self.0.delete_address_owned(token.to_owned(), id.to_owned()))
    }
}

/// Where each provider's API is, when not the provider's own: a proxy, or a stand-in in tests. Only the operator
/// sets these (in the control plane's environment), since every call carries a customer's token.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CloudApis {
    pub digitalocean: Option<String>,
    pub hetzner: Option<String>,
    pub vultr: Option<String>,
}

/// What a vendor is called with: the clouds, and whose word a client takes for a vendor's certificate.
#[derive(Debug, Clone)]
pub(crate) struct Vendors {
    /// The providers servers are created with, one per kind.
    pub(crate) clouds: Vec<(CloudKind, Cloud)>,
    /// The control plane's one `Trust` (decision 2228): the clouds are made with it, and what publishes names in DNS.
    pub(crate) trust: Trust,
}

impl Vendors {
    /// The real providers, each at its own API or the one `apis` names.
    pub(crate) fn new(apis: &CloudApis, trust: &Trust) -> Self {
        use weft_adapter_cloud::{DIGITALOCEAN_API, DigitalOcean, HETZNER_API, Hetzner, VULTR_API, Vultr};
        let digitalocean = DigitalOcean::at(apis.digitalocean.as_deref().unwrap_or(DIGITALOCEAN_API), trust);
        let hetzner = Hetzner::at(apis.hetzner.as_deref().unwrap_or(HETZNER_API), trust);
        let vultr = Vultr::at(apis.vultr.as_deref().unwrap_or(VULTR_API), trust);
        let clouds = vec![
            (CloudKind::DigitalOcean, Cloud::new(digitalocean)),
            (CloudKind::Hetzner, Cloud::new(hetzner)),
            (CloudKind::Vultr, Cloud::new(vultr)),
        ];
        Self { clouds, trust: trust.clone() }
    }
}
