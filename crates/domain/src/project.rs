//! A project: one GitHub repo deployed as one app. The only noun most people ever need.

use std::fmt;

use crate::ids::{ProjectId, TeamId};
use crate::names::ProjectSlug;
use crate::time::Timestamp;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum RepoError {
    #[error("a repository is written owner/name, such as acme/shop")]
    Shape,
    #[error("`{0}` is not a valid GitHub owner")]
    Owner(String),
    #[error("`{0}` is not a valid GitHub repository name")]
    Name(String),
}

/// A GitHub repository, `owner/name`. Compared case-insensitively, as GitHub does.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct RepoRef {
    owner: String,
    name: String,
}

impl RepoRef {
    pub fn parse(text: &str) -> Result<Self, RepoError> {
        let (owner, name) = text.trim().split_once('/').ok_or(RepoError::Shape)?;
        let owner_ok = (1..=39).contains(&owner.len())
            && owner.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
            && !owner.starts_with('-')
            && !owner.ends_with('-');
        if !owner_ok {
            return Err(RepoError::Owner(owner.to_owned()));
        }
        let name_ok = (1..=100).contains(&name.len())
            && name.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
            && name != "."
            && name != "..";
        if !name_ok {
            return Err(RepoError::Name(name.to_owned()));
        }
        Ok(Self { owner: owner.to_ascii_lowercase(), name: name.to_ascii_lowercase() })
    }

    pub fn owner(&self) -> &str {
        &self.owner
    }

    pub fn name(&self) -> &str {
        &self.name
    }
}

impl fmt::Display for RepoRef {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}/{}", self.owner, self.name)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Project {
    pub id: ProjectId,
    pub team: TeamId,
    pub name: ProjectSlug,
    pub repo: RepoRef,
    pub created_at: Timestamp,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_a_repository_as_github_writes_it() {
        let repo = RepoRef::parse("Acme-Co/Shop.Web_2").unwrap();
        assert_eq!(repo.to_string(), "acme-co/shop.web_2");
        assert_eq!((repo.owner(), repo.name()), ("acme-co", "shop.web_2"));
    }

    #[test]
    fn refuses_what_github_would_refuse() {
        assert_eq!(RepoRef::parse("shop"), Err(RepoError::Shape));
        assert_eq!(RepoRef::parse("-acme/shop"), Err(RepoError::Owner("-acme".to_owned())));
        assert_eq!(RepoRef::parse("acme/sh op"), Err(RepoError::Name("sh op".to_owned())));
        assert_eq!(RepoRef::parse("acme/.."), Err(RepoError::Name("..".to_owned())));
        assert_eq!(RepoRef::parse("acme/a/b"), Err(RepoError::Name("a/b".to_owned())));
    }
}
