//! One provider with several accounts, each a [`FakeCloud`] its own token opens: what a team meets that connects again
//! with a token of another account, or another project.

use weft_domain::{MachineId, MonthlyPrice};
use weft_ports::{ComputeProvider, FloatingAddress, Machine, NewMachine, OfferedSize, ProviderError};

use crate::compute::FakeCloud;

#[derive(Debug)]
pub struct CloudAccounts<'a>(pub Vec<&'a FakeCloud>);

impl CloudAccounts<'_> {
    fn of(&self, token: &str) -> Result<&FakeCloud, ProviderError> {
        let account = self.0.iter().find(|account| account.check(token).is_ok());
        account.copied().ok_or_else(|| ProviderError::Refused("unauthorized".to_owned()))
    }
}

impl ComputeProvider for CloudAccounts<'_> {
    async fn create(&self, token: &str, machine: &NewMachine<'_>) -> Result<Machine, ProviderError> {
        self.of(token)?.create(token, machine).await
    }

    async fn list(&self, token: &str, tag: &str) -> Result<Vec<Machine>, ProviderError> {
        self.of(token)?.list(token, tag).await
    }

    async fn destroy(&self, token: &str, id: &MachineId) -> Result<(), ProviderError> {
        self.of(token)?.destroy(token, id).await
    }

    async fn monthly_price(
        &self,
        token: &str,
        region: &str,
        size: &str,
    ) -> Result<MonthlyPrice, ProviderError> {
        self.of(token)?.monthly_price(token, region, size).await
    }

    async fn regions(&self, token: &str, size: &str) -> Result<Vec<String>, ProviderError> {
        self.of(token)?.regions(token, size).await
    }

    async fn sizes(&self, token: &str, region: &str) -> Result<Vec<OfferedSize>, ProviderError> {
        self.of(token)?.sizes(token, region).await
    }

    async fn create_address(
        &self,
        token: &str,
        region: &str,
        label: &str,
    ) -> Result<FloatingAddress, ProviderError> {
        self.of(token)?.create_address(token, region, label).await
    }

    async fn addresses(&self, token: &str) -> Result<Vec<FloatingAddress>, ProviderError> {
        ComputeProvider::addresses(self.of(token)?, token).await
    }

    async fn address(&self, token: &str, id: &str) -> Result<FloatingAddress, ProviderError> {
        self.of(token)?.address(token, id).await
    }

    async fn route_address(&self, token: &str, id: &str, machine: &str) -> Result<(), ProviderError> {
        self.of(token)?.route_address(token, id, machine).await
    }

    async fn delete_address(&self, token: &str, id: &str) -> Result<(), ProviderError> {
        self.of(token)?.delete_address(token, id).await
    }
}
