//! Idempotency keys on the wire (decision 0031): the header a write carries its key in, the header a replayed
//! answer carries, and the argument every write's MCP tool takes the key as.

/// Sent with a write: the same key on a retry gets the first answer back, and the write happens once.
pub const IDEMPOTENCY_KEY_HEADER: &str = "idempotency-key";

/// On an answer given again for a key already answered: `true`.
pub const REPLAYED_HEADER: &str = "idempotent-replayed";

/// The argument a write's MCP tool takes the key as, sent in the header rather than the body.
pub const IDEMPOTENCY_KEY_ARGUMENT: &str = "idempotency_key";
