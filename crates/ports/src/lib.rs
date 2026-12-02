//! Ports: what the application needs from the world, as traits.
//!
//! Each port has an in-memory fake in `weft-adapter-fakes` and a contract suite in `weft-testkit` that the
//! fake and every real adapter pass unchanged. Async methods return `impl Future + Send` so adapters can be
//! driven from any executor and the application never names one.

pub mod clock;
pub mod object_store;

pub use clock::Clock;
pub use object_store::{ObjectStore, StoreError, StoreOperation};
