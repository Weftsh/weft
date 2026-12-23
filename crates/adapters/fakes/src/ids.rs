use std::sync::atomic::{AtomicU64, Ordering};

use weft_ports::Ids;

/// Ids that count up from 1: `prj_1`, `prj_2`, ... Predictable, so tests can name what they expect. Requests' (`req`)
/// are counted apart, so that how many requests a test sent does not decide the id of what it made.
#[derive(Debug, Default)]
pub struct SequentialIds {
    all: AtomicU64,
    requests: AtomicU64,
}

impl Ids for SequentialIds {
    fn next(&self, prefix: &str) -> String {
        let count = if prefix == "req" { &self.requests } else { &self.all };
        format!("{prefix}_{}", count.fetch_add(1, Ordering::SeqCst) + 1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_up_from_one() {
        let ids = SequentialIds::default();
        let made = ["prj", "req", "rev", "req"].map(|prefix| ids.next(prefix));
        assert_eq!(made, ["prj_1", "req_1", "rev_2", "req_2"]);
    }
}
