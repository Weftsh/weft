//! How often a store's rows were read whole, every team's at once, for the tests that hold a call made every few seconds
//! to never doing so (decision 0162).

use std::fmt;
use std::sync::atomic::{AtomicUsize, Ordering};

/// It says no count of itself in its store's `Debug`, which a test reads to say that asking for something changed nothing
/// that the store holds.
#[derive(Default)]
pub(crate) struct Reads(AtomicUsize);

impl fmt::Debug for Reads {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Reads")
    }
}

impl Reads {
    pub(crate) fn one_more(&self) {
        self.0.fetch_add(1, Ordering::SeqCst);
    }

    pub(crate) fn so_far(&self) -> usize {
        self.0.load(Ordering::SeqCst)
    }
}
