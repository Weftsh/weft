use std::sync::Mutex;

use weft_domain::{BypassToken, ProjectId};
use weft_ports::{BypassStore, BypassStoreError};

use crate::lock;

#[derive(Debug, Default)]
pub struct MemoryBypass {
    tokens: Mutex<Vec<(ProjectId, BypassToken)>>,
}

impl BypassStore for MemoryBypass {
    async fn add(
        &self,
        project: &ProjectId,
        token: BypassToken,
        most: usize,
    ) -> Result<(), BypassStoreError> {
        let mut tokens = lock(&self.tokens);
        let kept = tokens.iter().filter(|(of, _)| of == project).count();
        if kept >= most {
            return Err(BypassStoreError::Full(kept));
        }
        tokens.push((project.clone(), token));
        Ok(())
    }

    async fn revoke(&self, project: &ProjectId, id: &str) -> Result<bool, BypassStoreError> {
        let mut tokens = lock(&self.tokens);
        let before = tokens.len();
        tokens.retain(|(p, t)| !(p == project && t.id == id));
        Ok(tokens.len() != before)
    }

    async fn list(&self, project: &ProjectId) -> Result<Vec<BypassToken>, BypassStoreError> {
        let mut mine: Vec<BypassToken> =
            lock(&self.tokens).iter().filter(|(p, _)| p == project).map(|(_, t)| t.clone()).collect();
        mine.sort_by(|a, b| (a.created_at, &a.id).cmp(&(b.created_at, &b.id)));
        Ok(mine)
    }

    async fn all(&self) -> Result<Vec<(ProjectId, BypassToken)>, BypassStoreError> {
        Ok(lock(&self.tokens).clone())
    }
}

impl MemoryBypass {
    /// Forgets the project's bypass tokens, for deleting it (decision 0193).
    pub fn forget_project(&self, project: &ProjectId) {
        lock(&self.tokens).retain(|(of, _)| of != project);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    weft_testkit::bypass_store_contract!((MemoryBypass::default(), ()));
}
