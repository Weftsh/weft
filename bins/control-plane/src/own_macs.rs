//! What this control plane signs to know again when it comes back, each under a key of its own, derived from the secret key
//! where it has one (decision 0176).

use std::sync::Arc;

use weft_adapter_crypto::HmacSha256;
use weft_ports::MessageAuth;

use crate::secret_keys::SecretKeys;

#[derive(Clone)]
pub(crate) struct OwnMacs {
    /// Signs the record a team publishes to prove a custom domain is its own (decision 0182).
    pub(crate) domain_proofs: Arc<dyn MessageAuth>,
    /// Makes the fingerprints idempotency keys are kept with, of requests that may hold a secret (decision 0031).
    pub(crate) fingerprints: Arc<dyn MessageAuth>,
    /// Signs what an MCP client is given to bring back: the state of a question, and a task's name (decision 0238).
    pub(crate) mcp_states: Arc<dyn MessageAuth>,
}

impl OwnMacs {
    /// Under keys that go with this process: nothing it signs is known after it.
    pub(crate) fn ephemeral() -> Self {
        let own = || Arc::new(HmacSha256::ephemeral()) as Arc<dyn MessageAuth>;
        Self { domain_proofs: own(), fingerprints: own(), mcp_states: own() }
    }

    pub(crate) fn of(keys: &SecretKeys) -> Self {
        Self {
            domain_proofs: Arc::clone(&keys.domain_proofs) as Arc<dyn MessageAuth>,
            fingerprints: Arc::clone(&keys.fingerprints) as Arc<dyn MessageAuth>,
            mcp_states: Arc::clone(&keys.mcp_states) as Arc<dyn MessageAuth>,
        }
    }
}
