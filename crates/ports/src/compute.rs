//! Servers Weft creates and removes in a customer's own cloud account (PRD, "Autoscaling"; decision 0021):
//! one port, an adapter per provider (DigitalOcean, Hetzner, Vultr), each passing the same contract.

use std::future::Future;

// `core::net` holds addresses alone, no sockets.
use core::net::IpAddr;

use weft_domain::{MachineId, MonthlyPrice};

/// A server to create: cloud-init runs `user_data` as root on its first boot, which installs Weft.
#[derive(Clone, Copy)]
pub struct NewMachine<'a> {
    pub name: &'a str,
    pub region: &'a str,
    pub size: &'a str,
    pub user_data: &'a str,
    /// Marks every server Weft made in the account, so it lists and removes only its own.
    pub tag: &'a str,
    /// Further tags the provider attaches (DigitalOcean's per-team firewall tag); discovery still uses `tag` alone.
    pub extra_tags: &'a [&'a str],
}

impl std::fmt::Debug for NewMachine<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // The user data holds the agent's token.
        f.debug_struct("NewMachine")
            .field("name", &self.name)
            .field("region", &self.region)
            .finish_non_exhaustive()
    }
}

/// A size a provider offers for servers in a region, as it describes it: what a team picks from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OfferedSize {
    /// The provider's name for it: `s-2vcpu-4gb`, `cx32`, `vc2-4c-8gb`.
    pub slug: String,
    pub vcpus: u32,
    /// Memory, in megabytes.
    pub memory_mb: u32,
    /// Disk, in gigabytes.
    pub disk_gb: u32,
    /// What one server of it costs a month in the region, in the provider's currency; `None` when the provider
    /// did not say.
    pub price: Option<MonthlyPrice>,
}

/// A server as the provider describes it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Machine {
    /// The provider's own id for it.
    pub id: MachineId,
    pub name: String,
    pub region: String,
    /// Its public IPv4 address, once it has one.
    pub ipv4: Option<String>,
}

/// An address the provider can route to any of the account's servers in its region (decision 0086): a Hetzner
/// Floating IP, a DigitalOcean or Vultr Reserved IP.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FloatingAddress {
    /// The provider's own id for it.
    pub id: String,
    pub address: IpAddr,
    /// The server it is routed to, by the provider's id for it.
    pub routed_to: Option<String>,
    /// What it was named, where the provider names them: DigitalOcean does not.
    pub label: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ProviderError {
    /// The token is wrong, expired, or may not do this.
    #[error("the provider refused the token: {0}")]
    Refused(String),
    /// No such server or address (it was removed already), size or region.
    #[error("the provider has no such thing: {0}")]
    NotFound(String),
    /// The provider answered, and would not make, route or remove it: an unknown region or size, the account's limit, or
    /// a server or an address it protects.
    #[error("the provider would not do it: {0}")]
    Rejected(String),
    #[error("the provider could not be reached: {0}")]
    Unavailable(String),
}

/// One cloud provider's servers, with a token the customer gave for their account.
///
/// - `create` makes a server and returns it; `list` returns every server carrying `tag`, and only those; `destroy`
///   removes one and no other, and is `NotFound` for one that is not there.
/// - `monthly_price` says what one server of `size` costs a month in `region`, in the provider's currency
///   (decision 0073); `NotFound` for a size or region the provider does not offer.
/// - `sizes` lists every size the provider offers for servers in `region` just now, smallest first (by memory, then
///   vCPUs, then name), each with its vCPUs, memory, disk and monthly price there; none for a region it does not
///   have.
/// - `regions` names every region where the provider offers `size`, sorted, each once, as the provider names them
///   (decision 0171); none for a size it does not offer.
/// - `create_address` makes an IPv4 address in `region` that the provider can route to any of the account's servers
///   there, routed to none yet, named `label` where the provider names them; `addresses` lists every such address the
///   account holds, a person's too; `address` reads one, with the server it is routed to; `route_address` routes it to
///   the server `machine`, from wherever it was routed; and `delete_address` gives it back, routed or not. Each is
///   `NotFound` for an address that is not there, and `route_address` for a server that is not.
/// - A wrong token is `Refused` for every call.
pub trait ComputeProvider: Send + Sync {
    fn create(
        &self,
        token: &str,
        machine: &NewMachine<'_>,
    ) -> impl Future<Output = Result<Machine, ProviderError>> + Send;

    fn list(
        &self,
        token: &str,
        tag: &str,
    ) -> impl Future<Output = Result<Vec<Machine>, ProviderError>> + Send;

    fn destroy(&self, token: &str, id: &MachineId) -> impl Future<Output = Result<(), ProviderError>> + Send;

    fn monthly_price(
        &self,
        token: &str,
        region: &str,
        size: &str,
    ) -> impl Future<Output = Result<MonthlyPrice, ProviderError>> + Send;

    fn regions(
        &self,
        token: &str,
        size: &str,
    ) -> impl Future<Output = Result<Vec<String>, ProviderError>> + Send;

    fn sizes(
        &self,
        token: &str,
        region: &str,
    ) -> impl Future<Output = Result<Vec<OfferedSize>, ProviderError>> + Send;

    fn create_address(
        &self,
        token: &str,
        region: &str,
        label: &str,
    ) -> impl Future<Output = Result<FloatingAddress, ProviderError>> + Send;

    fn addresses(
        &self,
        token: &str,
    ) -> impl Future<Output = Result<Vec<FloatingAddress>, ProviderError>> + Send;

    fn address(
        &self,
        token: &str,
        id: &str,
    ) -> impl Future<Output = Result<FloatingAddress, ProviderError>> + Send;

    fn route_address(
        &self,
        token: &str,
        id: &str,
        machine: &str,
    ) -> impl Future<Output = Result<(), ProviderError>> + Send;

    fn delete_address(&self, token: &str, id: &str)
    -> impl Future<Output = Result<(), ProviderError>> + Send;
}

/// A shared provider: what the control plane and a test can both hold.
impl<T: ComputeProvider + ?Sized> ComputeProvider for std::sync::Arc<T> {
    fn create(
        &self,
        token: &str,
        machine: &NewMachine<'_>,
    ) -> impl Future<Output = Result<Machine, ProviderError>> + Send {
        (**self).create(token, machine)
    }

    fn list(
        &self,
        token: &str,
        tag: &str,
    ) -> impl Future<Output = Result<Vec<Machine>, ProviderError>> + Send {
        (**self).list(token, tag)
    }

    fn destroy(&self, token: &str, id: &MachineId) -> impl Future<Output = Result<(), ProviderError>> + Send {
        (**self).destroy(token, id)
    }

    fn monthly_price(
        &self,
        token: &str,
        region: &str,
        size: &str,
    ) -> impl Future<Output = Result<MonthlyPrice, ProviderError>> + Send {
        (**self).monthly_price(token, region, size)
    }

    fn regions(
        &self,
        token: &str,
        size: &str,
    ) -> impl Future<Output = Result<Vec<String>, ProviderError>> + Send {
        (**self).regions(token, size)
    }

    fn sizes(
        &self,
        token: &str,
        region: &str,
    ) -> impl Future<Output = Result<Vec<OfferedSize>, ProviderError>> + Send {
        (**self).sizes(token, region)
    }

    fn create_address(
        &self,
        token: &str,
        region: &str,
        label: &str,
    ) -> impl Future<Output = Result<FloatingAddress, ProviderError>> + Send {
        (**self).create_address(token, region, label)
    }

    fn addresses(
        &self,
        token: &str,
    ) -> impl Future<Output = Result<Vec<FloatingAddress>, ProviderError>> + Send {
        (**self).addresses(token)
    }

    fn address(
        &self,
        token: &str,
        id: &str,
    ) -> impl Future<Output = Result<FloatingAddress, ProviderError>> + Send {
        (**self).address(token, id)
    }

    fn route_address(
        &self,
        token: &str,
        id: &str,
        machine: &str,
    ) -> impl Future<Output = Result<(), ProviderError>> + Send {
        (**self).route_address(token, id, machine)
    }

    fn delete_address(
        &self,
        token: &str,
        id: &str,
    ) -> impl Future<Output = Result<(), ProviderError>> + Send {
        (**self).delete_address(token, id)
    }
}
