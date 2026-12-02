//! In-memory fakes, one per port. Each passes its port's contract suite from `weft-testkit`, so a test that
//! passes against a fake says something about the real adapter too.

mod clock;
mod object_store;

pub use clock::ManualClock;
pub use object_store::MemoryStore;
