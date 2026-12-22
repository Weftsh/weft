//! What a provider can do to a caller, which a test has [`FakeCloud`] do.

use super::{FakeCloud, lock};

/// What the fake does wrong, until it has done it or a test says otherwise.
#[derive(Debug, Default)]
pub(super) struct Faults {
    /// How many lists from now on leave out the server of this name.
    left_out: Option<(String, u32)>,
}

impl FakeCloud {
    /// The next `lists` lists leave out the server named `name`, as one read a page at a time can when another server
    /// is removed between two of its pages.
    pub fn leave_out_of_lists(&self, name: &str, lists: u32) {
        lock(&self.faults).left_out = Some((name.to_owned(), lists));
    }

    /// The server the list asked for now leaves out, if it leaves one out.
    pub(super) fn left_out(&self) -> Option<String> {
        let mut faults = lock(&self.faults);
        let (name, lists) = faults.left_out.take()?;
        if lists > 1 {
            faults.left_out = Some((name.clone(), lists - 1));
        }
        (lists > 0).then_some(name)
    }
}
