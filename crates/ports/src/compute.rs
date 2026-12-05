//! Servers Weft creates and removes in a customer's own cloud account (PRD, "Autoscaling"; decision 0021):
//! one port, an adapter per provider (DigitalOcean, Hetzner, Vultr), each passing the same contract.

use std::future::Future;

use weft_domain::MonthlyPrice;

/// A server to create: cloud-init runs `user_data` as root on its first boot, which installs Weft.
#[derive(Clone, Copy)]
pub struct NewMachine<'a> {
    pub name: &'a str,
    pub region: &'a str,
    pub size: &'a str,
    pub user_data: &'a str,
    /// Marks every server Weft made in the account, so it lists and removes only its own.
    pub tag: &'a str,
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

/// A server as the provider describes it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Machine {
    /// The provider's own id for it.
    pub id: String,
    pub name: String,
    pub region: String,
    /// Its public IPv4 address, once it has one.
    pub ipv4: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ProviderError {
    /// The token is wrong, expired, or may not do this.
    #[error("the provider refused the token: {0}")]
    Refused(String),
    /// No such server (it was removed already).
    #[error("no such server at the provider: {0}")]
    NotFound(String),
    /// The provider would not create it: an unknown region or size, or the account's limit.
    #[error("the provider would not create the server: {0}")]
    Rejected(String),
    #[error("the provider could not be reached: {0}")]
    Unavailable(String),
}

/// One cloud provider's servers, with a token the customer gave for their account.
///
/// - `create` makes a server and returns it; `list` returns every server carrying `tag`, and only those;
///   `destroy` removes one, and is `NotFound` for one that is not there.
/// - `monthly_price` says what one server of `size` costs a month in `region`, in the provider's currency
///   (decision 0073); `NotFound` for a size or region the provider does not offer.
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

    fn destroy(&self, token: &str, id: &str) -> impl Future<Output = Result<(), ProviderError>> + Send;

    fn monthly_price(
        &self,
        token: &str,
        region: &str,
        size: &str,
    ) -> impl Future<Output = Result<MonthlyPrice, ProviderError>> + Send;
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

    fn destroy(&self, token: &str, id: &str) -> impl Future<Output = Result<(), ProviderError>> + Send {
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
}
