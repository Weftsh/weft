//! The time, injected. No code outside an adapter reads the system clock.

use weft_domain::Timestamp;

pub trait Clock: Send + Sync {
    fn now(&self) -> Timestamp;
}
