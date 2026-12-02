use std::sync::atomic::{AtomicU64, Ordering};

use weft_ports::Ids;

/// Ids that count up from 1: `prj_1`, `prj_2`, ... Predictable, so tests can name what they expect.
#[derive(Debug, Default)]
pub struct SequentialIds(AtomicU64);

impl Ids for SequentialIds {
    fn next(&self, prefix: &str) -> String {
        format!("{prefix}_{}", self.0.fetch_add(1, Ordering::SeqCst) + 1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_up_from_one() {
        let ids = SequentialIds::default();
        assert_eq!((ids.next("prj"), ids.next("rev")), ("prj_1".to_owned(), "rev_2".to_owned()));
    }
}
