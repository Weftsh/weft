//! What several tables hold, read in one statement: each table's rows come gathered into one JSON array, a column of the
//! only row there is, and go through the function that reads that table everywhere else (decision 0265).

use serde::de::DeserializeOwned;

/// A table's rows as the text of one JSON array, an array of its columns each; null for no rows.
macro_rules! gathered {
    ($columns:expr, $from:expr, $order:expr) => {
        concat!(
            "(SELECT json_agg(json_build_array(",
            $columns,
            ") ORDER BY ",
            $order,
            ")::text FROM ",
            $from,
            ")"
        )
    };
}
pub(crate) use gathered;

/// The same with an object for each row, for a table of more columns than a tuple has. `$order` is of `o`, the rows.
macro_rules! gathered_by_name {
    ($columns:expr, $from:expr, $order:expr) => {
        concat!(
            "(SELECT json_agg(o ORDER BY ",
            $order,
            ")::text FROM (SELECT ",
            $columns,
            " FROM ",
            $from,
            ") o)"
        )
    };
}
pub(crate) use gathered_by_name;

/// The team's projects, for the tables whose rows name a project and no team. As an array, whose rows are looked up by the
/// table's index: joined, a table of a few thousand rows is read whole.
macro_rules! of_the_team {
    () => {
        "project = ANY (ARRAY(SELECT id FROM projects WHERE team = $1))"
    };
}
pub(crate) use of_the_team;

/// The one project a statement is about: the team's (`$1`), by its name (`$3`, or the parameter given).
macro_rules! of_the_project {
    () => {
        $crate::gathered::of_the_project!("$3")
    };
    ($name:literal) => {
        concat!("project = (SELECT id FROM projects WHERE team = $1 AND name = ", $name, ")")
    };
}
pub(crate) use of_the_project;

pub(crate) fn rows<R: DeserializeOwned>(gathered: Option<&str>) -> Result<Vec<R>, serde_json::Error> {
    gathered.map_or_else(|| Ok(Vec::new()), serde_json::from_str)
}
