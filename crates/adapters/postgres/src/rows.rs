//! Many rows read into the domain, each on its own: one this release cannot read costs itself, never the others read
//! with it. A control plane reads what every release before it wrote, and, once an operator goes back a release, what a
//! later one did.

use std::collections::BTreeSet;
use std::fmt::Display;
use std::hash::{Hash, Hasher};
use std::sync::{Mutex, PoisonError};

use serde::de::DeserializeOwned;
use serde_json::{Map, Value};
use sqlx::postgres::PgRow;
use sqlx::{Decode, Postgres, Row as _, Type};

/// A row that names itself by its first column, for the operator to look up.
pub(crate) trait Named {
    fn name(&self) -> String;
}

impl Named for &PgRow {
    fn name(&self) -> String {
        self.try_get(0).unwrap_or_default()
    }
}

/// A value both a column and JSON hold.
pub(crate) trait Kept: DeserializeOwned + Type<Postgres> + for<'r> Decode<'r, Postgres> {}

impl<T: DeserializeOwned + Type<Postgres> + for<'r> Decode<'r, Postgres>> Kept for T {}

/// A row read by its columns' names: one of a query of its table, or one gathered as JSON with other tables' (decision
/// 0265).
pub(crate) trait Columns {
    fn column<T: Kept>(&self, name: &str) -> Result<T, String>;
}

impl Columns for PgRow {
    fn column<T: Kept>(&self, name: &str) -> Result<T, String> {
        self.try_get(name).map_err(|e| e.to_string())
    }
}

impl Columns for Map<String, Value> {
    fn column<T: Kept>(&self, name: &str) -> Result<T, String> {
        let value = self.get(name).ok_or_else(|| format!("no column {name}"))?;
        T::deserialize(value).map_err(|e| format!("column {name}: {e}"))
    }
}

/// One gathered as JSON has its columns in no order.
impl Named for &Map<String, Value> {
    fn name(&self) -> String {
        self.column("id").unwrap_or_default()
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

/// How many a process names in its life, so that what it remembers of them stays small.
const MOST_SAID: usize = 1_000;

/// The rows said already, each by a hash of its name and of why. A routing table is read at every poll of every server
/// of a team, and one row must not write a line at each.
#[cfg(not(test))]
fn said_already() -> &'static Mutex<BTreeSet<u64>> {
    static SAID: Mutex<BTreeSet<u64>> = Mutex::new(BTreeSet::new());
    &SAID
}

/// Each test's own: `cargo test` runs them in one process, a thread each, and a row one of them read is news to the next.
#[cfg(test)]
fn said_already() -> &'static Mutex<BTreeSet<u64>> {
    thread_local! {
        static SAID: &'static Mutex<BTreeSet<u64>> = Box::leak(Box::default());
    }
    SAID.with(|said| *said)
}

/// Whether the row `name`, which cannot be read for `why`, is yet to be said; once this answers, it is not.
fn to_say(said: &mut BTreeSet<u64>, name: &str, why: &str) -> bool {
    // Kept and compared in this process alone.
    // ast-grep-ignore: hash-kept-of-this-build
    let mut row = std::hash::DefaultHasher::new();
    (name, why).hash(&mut row);
    said.len() < MOST_SAID && said.insert(row.finish())
}

/// What each of `rows` reads as, in their order. Those that `read` refuses are left out and said to the operator, once
/// a process, with their table and their keys: whoever reads the list is told less, never something wrong. What must
/// be refused or shown when it cannot be read (a takedown, a rule of a firewall) is made its closed reading in `read`,
/// not left out here.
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
                let why = error.to_string();
                let mut said = said_already().lock().unwrap_or_else(PoisonError::into_inner);
                if names.len() < MOST_NAMED && to_say(&mut said, &name, &why) {
                    names.push(name);
                    first.get_or_insert(why);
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

    /// A routing table is read at every poll of every server of a team.
    #[test]
    fn a_row_nobody_can_read_is_said_once_however_often_its_list_is_read() {
        let read = |rows: &[(&'static str, i64)]| {
            let read = |(_, n)| u64::try_from(n).map_err(|e| crate::corrupt("projects", e));
            weft_testkit::traced(|| readable(rows.iter().copied(), read)).1
        };
        assert_eq!(read(&[("prj_a", -1), ("prj_b", 2)]).len(), 1);
        assert_eq!(read(&[("prj_a", -1), ("prj_b", 2)]), []);
        let said = read(&[("prj_a", -1), ("prj_b", -2)]);
        let named: Vec<&str> = said.iter().map(|said| said.fields["rows"].as_str()).collect();
        assert_eq!(named, ["prj_b"], "one that stopped being readable since is said");
    }

    /// `cargo test` runs every test of this crate in one process, each on a thread of its own, and many put in the same
    /// unreadable row.
    #[test]
    fn a_row_two_tests_read_is_said_to_each_of_them_once() {
        let read = || {
            let read = |(_, n)| u64::try_from(n).map_err(|e| crate::corrupt("teams", e));
            weft_testkit::traced(|| readable([("team_a", -1_i64)], read)).1.len()
        };
        let test = || std::thread::spawn(move || (read(), read())).join().unwrap();
        assert_eq!([test(), test()], [(1, 0), (1, 0)]);
    }

    #[test]
    fn no_more_rows_are_said_than_a_process_remembers() {
        let mut said = BTreeSet::new();
        let row = |n: usize| format!("prj_{n}");
        let asked = (0..MOST_SAID * 2).filter(|n| to_say(&mut said, &row(*n), "why")).count();
        assert_eq!((asked, said.len()), (MOST_SAID, MOST_SAID));
    }
}
