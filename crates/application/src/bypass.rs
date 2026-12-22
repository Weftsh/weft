//! A project's bypass tokens: made, shown once, kept as digests, revoked.

use weft_domain::{BypassToken, MAX_BYPASS_TOKENS, ProjectId, TokenScope};
use weft_ports::{BypassStore, BypassStoreError, Clock, Ids, Tokens};

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum BypassError {
    #[error("`{0}` is not a scope: use previews, or previews-and-production")]
    UnknownScope(String),
    #[error("{0}")]
    Store(#[from] BypassStoreError),
}

/// The ports the bypass use cases need.
#[derive(Debug)]
pub struct Bypass<'a, S, T: ?Sized, I: ?Sized, C: ?Sized> {
    pub store: &'a S,
    pub tokens: &'a T,
    pub ids: &'a I,
    pub clock: &'a C,
}

impl<S: BypassStore, T: Tokens + ?Sized, I: Ids + ?Sized, C: Clock + ?Sized> Bypass<'_, S, T, I, C> {
    /// A new token for `project`, which has at most `MAX_BYPASS_TOKENS`: the token itself, which is never kept, and what
    /// is kept.
    pub async fn create(
        &self,
        project: &ProjectId,
        scope: &str,
    ) -> Result<(String, BypassToken), BypassError> {
        let scope = TokenScope::parse(scope).ok_or_else(|| BypassError::UnknownScope(scope.to_owned()))?;
        let token = self.tokens.issue();
        let kept = BypassToken {
            id: self.ids.next("byp"),
            digest: self.tokens.digest(&token),
            scope,
            created_at: self.clock.now(),
        };
        self.store.add(project, kept.clone(), MAX_BYPASS_TOKENS).await?;
        Ok((token, kept))
    }

    pub async fn list(&self, project: &ProjectId) -> Result<Vec<BypassToken>, BypassError> {
        Ok(self.store.list(project).await?)
    }

    /// Whether the project had that token.
    pub async fn revoke(&self, project: &ProjectId, id: &str) -> Result<bool, BypassError> {
        Ok(self.store.revoke(project, id).await?)
    }
}

#[cfg(test)]
mod tests {
    use weft_adapter_fakes::{ManualClock, MemoryBypass, SequentialIds, TestTokens};
    use weft_testkit::block_on;

    use super::*;

    #[test]
    fn keeps_only_the_digest_of_a_token_it_shows_once() {
        let (store, tokens, ids, clock) =
            (MemoryBypass::default(), TestTokens::default(), SequentialIds::default(), ManualClock::at(5));
        let bypass = Bypass { store: &store, tokens: &tokens, ids: &ids, clock: &clock };
        let shop = ProjectId::parse("prj_shop").unwrap();
        let (token, kept) = block_on(bypass.create(&shop, "")).unwrap();
        assert_eq!((kept.scope, kept.digest.clone()), (TokenScope::Previews, tokens.digest(&token)));
        let listed = block_on(bypass.list(&shop)).unwrap();
        assert!(!format!("{listed:?}").contains(&token));
        assert_eq!(
            block_on(bypass.create(&shop, "everything")),
            Err(BypassError::UnknownScope("everything".to_owned()))
        );
        assert!(block_on(bypass.revoke(&shop, &kept.id)).unwrap());
    }
}
