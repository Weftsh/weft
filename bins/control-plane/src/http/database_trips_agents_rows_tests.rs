//! How a row of `AGENT_CALLS` is read that is on another: its number is both together, and one that is off says which of
//! the two to change.

use std::collections::BTreeSet;

use super::{AGENT_CALLS, Call, Cost, HELD};

type Part = fn(Cost) -> usize;

/// What a cost is of, each held by itself.
pub(super) const PARTS: [(&str, Part); 2] = [("trips to the database", |of| of.0), ("pings", |of| of.1)];

/// What `call` costs with the rows it is on.
pub(super) fn whole(call: &str, numbers: fn(Call) -> Cost) -> Cost {
    let row = AGENT_CALLS.iter().find(|(name, ..)| *name == call).unwrap();
    let (own, on) = (numbers(*row), row.2.map_or((0, 0), |on| whole(on, numbers)));
    (own.0 + on.0, own.1 + on.1)
}

/// Which part of a number that is off is to be changed: that of the row `on`, `beside`, where that one is `off` too, or
/// the call's `own`.
pub(super) fn part_to_change(on: &str, beside: usize, own: usize, off: bool) -> String {
    let which = if off {
        "is off too: change that row, and count again".to_owned()
    } else {
        format!("is right: change this call's own {own}")
    };
    format!("{beside} of its number are the row of \"{on}\", which {which}.\n")
}

#[test]
fn a_number_that_is_off_names_the_row_to_change() {
    let of_both = part_to_change(HELD, 5, 1, true);
    assert_eq!(
        of_both,
        "5 of its number are the row of \"a held claim\", which is off too: change that row, and count again.\n"
    );
    let of_one = part_to_change(HELD, 5, 1, false);
    assert_eq!(
        of_one,
        "5 of its number are the row of \"a held claim\", which is right: change this call's own 1.\n"
    );
}

/// Counted in the table's order, a row under the one that is on it would not yet be known to be off.
#[test]
fn a_row_stands_below_the_one_it_is_on() {
    let mut above = BTreeSet::new();
    for (call, _, on, ..) in AGENT_CALLS {
        assert!(on.is_none_or(|on| above.contains(on)), "{call} is on {on:?}, which is not above it");
        assert!(above.insert(*call), "two rows are {call}");
    }
}
