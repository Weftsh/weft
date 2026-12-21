//! A marketplace service instance's name, unique in its team.

use std::fmt;

/// Longest instance name.
pub const MAX_SERVICE_NAME_LEN: usize = 30;
/// Most marketplace services one team may run.
pub const MAX_SERVICES: usize = 50;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum MarketplaceNameError {
    #[error(
        "a marketplace service name is 1 to {MAX_SERVICE_NAME_LEN} lowercase letters, digits and single \
         hyphens, starting with a letter"
    )]
    BadName,
}

/// An instance name: `shop-db`, `cache`.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct MarketplaceName(String);

impl MarketplaceName {
    pub fn parse(name: &str) -> Result<Self, MarketplaceNameError> {
        let first = name.chars().next().ok_or(MarketplaceNameError::BadName)?;
        let allowed = name.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-');
        if name.len() > MAX_SERVICE_NAME_LEN
            || !allowed
            || !first.is_ascii_lowercase()
            || name.ends_with('-')
            || name.contains("--")
        {
            return Err(MarketplaceNameError::BadName);
        }
        Ok(Self(name.to_owned()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for MarketplaceName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}
