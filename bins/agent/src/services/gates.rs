//! What holds up a command or a call in the tests of a service's work, until they let it on.

use std::collections::BTreeSet;
use std::sync::Mutex;
use std::time::Duration;

/// Where a gate named here is shut, whatever comes to it waits.
#[derive(Default)]
pub(crate) struct Gates(Mutex<BTreeSet<&'static str>>);

impl Gates {
    pub(crate) fn shut(&self, gate: &'static str) {
        self.0.lock().unwrap().insert(gate);
    }

    pub(crate) fn open(&self, gate: &str) {
        self.0.lock().unwrap().remove(gate);
    }

    /// Whether it had to wait.
    pub(crate) fn pass(&self, gate: &str) -> bool {
        let mut waited = false;
        while self.0.lock().unwrap().contains(gate) {
            waited = true;
            std::thread::sleep(Duration::from_millis(1));
        }
        waited
    }
}
