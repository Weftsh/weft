//! Many rows read into the domain, each on its own: one this release cannot read costs itself, never the others read
//! with it. A control plane reads what every release before it wrote, and, once an operator goes back a release, what a
//! later one did.

use std::fmt::Display;

use sqlx::Row as _;
use sqlx::postgres::PgRow;

/// A row that names itself by its first column, for the operator to look up.
pub(crate) trait Named {
    fn name(&self) -> String;
}

impl Named for &PgRow {
    fn name(&self) -> String {
        self.try_get(0).unwrap_or_default()
    }
}

macro_rules! named_by_the_first {
    ($first:ident $(, $rest:ident)*) => {
        impl<$first: Display $(, $rest)*> Named for ($first, $($rest,)*) {
            fn name(&self) -> String {
                self.0.to_string()
            }
        }
        named_by_the_first!($($rest),*);
    };
    () => {};
}
named_by_the_first!(A, B, C, D, E, F, G, H, I, J, K, L, M, N, O, P);

/// How many of a list's unreadable rows are named, so that a table full of them is one line for the operator, not all.
const MOST_NAMED: usize = 10;

/// What each of `rows` reads as, in their order. Those that `read` refuses are left out and said to the operator, with
/// their table and their keys: whoever reads the list is told less, never something wrong. What must be refused or
/// shown when it cannot be read (a takedown, a rule of a firewall) is made its closed reading in `read`, not left out
/// here.
pub(crate) fn readable<R: Named, T, E: Display>(
    rows: impl IntoIterator<Item = R>,
    mut read: impl FnMut(R) -> Result<T, E>,
) -> Vec<T> {
    let (mut all, mut names, mut left_out, mut first) = (Vec::new(), Vec::new(), 0_u64, None);
    for row in rows {
        let name = row.name();
        match read(row) {
            Ok(value) => all.push(value),
            Err(error) => {
                left_out += 1;
                first.get_or_insert(error);
                if names.len() < MOST_NAMED {
                    names.push(name);
                }
            }
        }
    }
    if let Some(error) = first {
        let rows = names.join(", ");
        tracing::error!(%rows, left_out, %error, "left out of a list: this release cannot read these rows");
    }
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rows_nobody_can_read_cost_themselves_and_are_said_once() {
        let rows = vec![("srv_a", 1_i64), ("srv_b", -1), ("srv_c", 3), ("srv_d", -4)];
        let (read, said) = weft_testkit::traced(|| {
            readable(rows, |(_, n)| u64::try_from(n).map_err(|e| crate::corrupt("servers", e)))
        });
        assert_eq!(read, [1, 3]);
        let [said] = said.as_slice() else { panic!("said once for the list: {said:?}") };
        assert_eq!(said.fields["rows"], "srv_b, srv_d");
        assert!(said.fields["error"].contains("`servers`"), "{said:?}");
    }
}
