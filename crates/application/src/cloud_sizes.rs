//! The size of the servers Weft makes in a cloud account, picked by the team from those the provider offers there
//! (decision 0021): listing them, and changing the account's. Left alone, an account keeps the size Weft picks
//! (2 vCPUs and about 4 GB). A change applies to the servers made after it; those already made keep their size.

use weft_domain::{CloudAccount, CloudKind, asked_size};
use weft_ports::{Clock, CloudStore, ComputeProvider, Ids, OfferedSize, Sealer};

use super::cloud_errors::CloudError;
use super::clouds::{Clouds, priced, refused};

/// What a provider offers in a region, and which of them is the size Weft picks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SizesOffered {
    pub kind: CloudKind,
    pub region: String,
    /// The size Weft picks for the provider when none is picked.
    pub default: &'static str,
    /// The account's size there, when the team has an account with the provider in that region.
    pub current: Option<String>,
    pub sizes: Vec<OfferedSize>,
}

/// A region as a team asked for it, as `connect` reads it.
pub(crate) fn region_name(region: &str) -> Result<String, CloudError> {
    let region = region.trim().to_ascii_lowercase();
    if region.is_empty()
        || region.len() > 40
        || !region.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
    {
        return Err(CloudError::InvalidRegion(region));
    }
    Ok(region)
}

impl<S: CloudStore, X: Sealer + ?Sized, I: Ids + ?Sized, C: Clock + ?Sized> Clouds<'_, S, X, I, C> {
    /// The sizes `kind` offers in `region` for `token`, checked with the provider: what the connect form offers
    /// before the account is connected. The token is used for this call alone, never kept.
    pub async fn sizes_for_token(
        &self,
        provider: &impl ComputeProvider,
        kind: CloudKind,
        region: &str,
        token: &str,
    ) -> Result<SizesOffered, CloudError> {
        let region = region_name(region)?;
        let sizes = provider.sizes(token.trim(), &region).await.map_err(|e| refused(kind, e))?;
        let current = self
            .store
            .accounts(self.team)
            .await?
            .into_iter()
            .find(|a| a.kind == kind && a.region == region)
            .map(|a| a.size().to_owned());
        Ok(SizesOffered { kind, region, default: kind.size(), current, sizes })
    }

    /// The sizes `kind` offers in its connected account's region, read with the account's sealed token.
    pub async fn sizes_of_account(
        &self,
        provider: &impl ComputeProvider,
        kind: CloudKind,
    ) -> Result<SizesOffered, CloudError> {
        let (account, token) = self.account(kind).await?;
        let sizes = provider.sizes(&token, &account.region).await.map_err(|e| refused(kind, e))?;
        let current = Some(account.size().to_owned());
        Ok(SizesOffered { kind, region: account.region, default: kind.size(), current, sizes })
    }

    /// Makes the servers Weft makes in `kind`'s account from now on of `size`, as the provider names it, checked
    /// against what the provider offers in the account's region; empty goes back to the size Weft picks. Reads what
    /// a server of it costs again.
    pub async fn set_size(
        &self,
        provider: &impl ComputeProvider,
        kind: CloudKind,
        size: &str,
    ) -> Result<CloudAccount, CloudError> {
        let asked = asked_size(size).map_err(CloudError::InvalidSize)?;
        let (account, token) = self.account(kind).await?;
        let chosen = asked.clone().unwrap_or_else(|| kind.size().to_owned());
        let offered = provider.sizes(&token, &account.region).await.map_err(|e| refused(kind, e))?;
        let names: Vec<String> = offered.iter().map(|s| s.slug.clone()).collect();
        // A provider that lists nothing there just now cannot say the size is wrong: it is checked as connecting
        // checks it, against where the provider makes that size.
        let offered_here = if names.is_empty() {
            provider.regions(&token, &chosen).await.map_err(|e| refused(kind, e))?.contains(&account.region)
        } else {
            names.contains(&chosen)
        };
        if !offered_here {
            return Err(CloudError::NoSuchSize {
                kind: kind.as_str(),
                size: chosen,
                region: account.region,
                offered: names,
            });
        }
        let price = priced(provider, &token, &account.region, &chosen).await;
        // The size Weft picks is kept as none picked, so an account left at it reads as it always did.
        let stored = asked.filter(|s| s != kind.size());
        if !self.store.set_size(&account, stored.clone(), price.clone()).await? {
            self.connected(kind).await?;
            let moved = format!("{} was connected in another region meanwhile: try again", kind.as_str());
            return Err(CloudError::Unavailable(moved));
        }
        Ok(CloudAccount { size: stored, price, ..account })
    }
}

#[cfg(test)]
#[path = "cloud_sizes_tests.rs"]
mod sizes_tests;
