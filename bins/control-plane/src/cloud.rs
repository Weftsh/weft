//! The cloud providers as the control plane holds them: whichever adapter each kind was given, behind one
//! object-safe trait. What a call borrows is copied, so the boxed future borrows the provider alone.

use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

use weft_domain::CloudKind;
use weft_ports::{ComputeProvider, Machine, NewMachine, ProviderError};

type Pending<'a, T> = Pin<Box<dyn Future<Output = Result<T, ProviderError>> + Send + 'a>>;

/// A server to create, everything owned.
struct Owned {
    token: String,
    name: String,
    region: String,
    size: String,
    user_data: String,
    tag: String,
}

trait RunCompute: Send + Sync {
    fn create_owned(&self, new: Owned) -> Pending<'_, Machine>;
    fn list_owned(&self, token: String, tag: String) -> Pending<'_, Vec<Machine>>;
    fn destroy_owned(&self, token: String, id: String) -> Pending<'_, ()>;
}

impl<T: ComputeProvider> RunCompute for T {
    fn create_owned(&self, new: Owned) -> Pending<'_, Machine> {
        Box::pin(async move {
            let machine = NewMachine {
                name: &new.name,
                region: &new.region,
                size: &new.size,
                user_data: &new.user_data,
                tag: &new.tag,
            };
            self.create(&new.token, &machine).await
        })
    }

    fn list_owned(&self, token: String, tag: String) -> Pending<'_, Vec<Machine>> {
        Box::pin(async move { self.list(&token, &tag).await })
    }

    fn destroy_owned(&self, token: String, id: String) -> Pending<'_, ()> {
        Box::pin(async move { self.destroy(&token, &id).await })
    }
}

/// One provider, shared by every request.
#[derive(Clone)]
pub struct Cloud(Arc<dyn RunCompute>);

impl Cloud {
    pub fn new(provider: impl ComputeProvider + 'static) -> Self {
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
        self.0.create_owned(Owned {
            token: token.to_owned(),
            name: machine.name.to_owned(),
            region: machine.region.to_owned(),
            size: machine.size.to_owned(),
            user_data: machine.user_data.to_owned(),
            tag: machine.tag.to_owned(),
        })
    }

    fn list(
        &self,
        token: &str,
        tag: &str,
    ) -> impl Future<Output = Result<Vec<Machine>, ProviderError>> + Send {
        self.0.list_owned(token.to_owned(), tag.to_owned())
    }

    fn destroy(&self, token: &str, id: &str) -> impl Future<Output = Result<(), ProviderError>> + Send {
        self.0.destroy_owned(token.to_owned(), id.to_owned())
    }
}

/// The real providers, one per kind.
pub(crate) fn real() -> Vec<(CloudKind, Cloud)> {
    vec![
        (CloudKind::DigitalOcean, Cloud::new(weft_adapter_cloud::DigitalOcean::default())),
        (CloudKind::Hetzner, Cloud::new(weft_adapter_cloud::Hetzner::default())),
        (CloudKind::Vultr, Cloud::new(weft_adapter_cloud::Vultr::default())),
    ]
}
