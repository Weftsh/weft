//! How often a fake was read, for a test that holds a caller to reading less. A read changes nothing a store keeps, so
//! the count is not in its `Debug`, by which a test sees whether a refused call changed anything.

use std::fmt;
use std::sync::atomic::{AtomicUsize, Ordering};

#[derive(Default)]
pub(crate) struct Reads(AtomicUsize);

impl Reads {
    pub(crate) fn one_more(&self) {
        self.0.fetch_add(1, Ordering::SeqCst);
    }

    pub(crate) fn so_far(&self) -> usize {
        self.0.load(Ordering::SeqCst)
    }
}

impl fmt::Debug for Reads {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Reads")
    }
}

#[cfg(test)]
mod tests {
    use weft_testkit::block_on;

    use crate::{MemoryAbuse, MemoryDomains, MemoryServers};

    #[test]
    fn a_read_leaves_each_fake_looking_as_it_was() {
        use weft_ports::{AbuseStore, DomainStore, ServerStore};
        let (servers, domains, abuse) =
            (MemoryServers::default(), MemoryDomains::default(), MemoryAbuse::default());
        let looks = || format!("{servers:?} {domains:?} {abuse:?}");
        let before = looks();
        block_on(servers.placements()).unwrap();
        block_on(domains.all()).unwrap();
        block_on(abuse.taken_down()).unwrap();
        assert_eq!([servers.whole_reads(), domains.whole_reads(), abuse.whole_reads()], [1, 1, 1]);
        assert_eq!(looks(), before);
    }
}
