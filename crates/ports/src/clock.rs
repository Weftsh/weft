//! The time, injected. No code outside an adapter reads the system clock.

use weft_domain::Timestamp;

pub trait Clock: Send + Sync {
    fn now(&self) -> Timestamp;
}

/// A shared clock is a clock, so a test can keep a handle to the one it gave the system and move it.
impl<C: Clock + ?Sized> Clock for std::sync::Arc<C> {
    fn now(&self) -> Timestamp {
        (**self).now()
    }
}
