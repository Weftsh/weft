# 0265: What a page shows is read in one statement, each table as JSON through its own reader

Date: 2026-12-24. Status: accepted. Issue #405, of epic #398. It builds on 0041 and 0193.

## Question

`servers.list` asked the database eleven things after the sign-in check, one after the other. The hosted control plane's
database is not next door, so a page waits for each. The answers come from eleven tables with nothing in common but the
team. How are they asked for together, without a second way to read each table, and without one team's rows reaching
another's page?

## Decision

- **One `SELECT` whose columns are each one table's rows**, gathered with `json_agg(json_build_array(...))` over the
  columns that table's reader takes, in its order (`crates/adapters/postgres/src/server_list.rs`). The answer is one row.
  A table with more columns than a tuple has (projects) comes as objects and is read by name (`rows::Columns`).
- **The rows go through the function that reads the table everywhere else**, inside `readable`: a row this release cannot
  read is left out and said in the log, and the rest is shown. Columns are named once, in the table's own macro.
- **Every part has the team in its own `WHERE`.** A table with no team of its own is asked for
  `project = ANY (ARRAY(SELECT id FROM projects WHERE team = $1))`. As an array and not a join: joined, Postgres reads a
  table of a few thousand rows whole.
- **What may fail alone is asked alone, at the same time.** A statement fails as a whole. The list is shown without the
  servers made in a cloud where the cloud accounts cannot be read, so those are the second statement, and neither waits
  for the other.
- **A secret is not selected.** Whether there is a sealed key is asked as `sealed_key IS NOT NULL`, and what comes back is
  a type with no place for one (`ShownConnection`). The reader is handed an empty one in its place, so its checks hold.
- **The control plane asks through a trait of its own** (`ReadServerList`), as it does to delete a project (0193): in
  Postgres in one go, in memory store by store. What is made of the rows is one function for both. One test makes the same
  world in both and holds both to the same bytes.

## Why

- **Joins** give a row for each pair of things that have nothing to do with each other.
- **A view, or a function in the database**, is a second place for what a row means, changed by migrations that only
  widen, while two releases run beside each other.
- **All statements sent at once, each on a connection of its own**, takes eleven of the ten connections there are (0244).
- **Several statements in one message** cannot carry parameters.
- JSON keeps text, whole numbers, yes and no, lists and nothing as they are, which is all these columns hold. `bytea` does
  not go through it as it is. None is asked for here, and a page that needs one selects it as a column of its own.

## Consequences

- The list is of one moment. Before, an app that moved between two reads could be shown on both servers or on neither.
- A column added to a reader's macro is in the list too, with nothing to change here. If it is a secret, it is not to go
  into a macro a page's statement uses.
- Measured with 200 teams of 50 servers and 50 projects each: every table by an index, about 3 ms.
- The next page's reads are joined the same way, in a module of their own, with their number lowered in `CALLS`
  (`bins/control-plane/src/http/database_trips_tests.rs`).
- `projects.list` is the second (#407): one statement, as nothing it reads may fail alone. What both statements are
  written with is in `gathered.rs`. The newest row of each project is looked up project by project (`CROSS JOIN LATERAL`
  with `LIMIT 1`): with `DISTINCT ON`, Postgres reads every deployment a project ever had to show one.
- A project's page is next (#409): `projects.get` is the statement of `projects.list`, as a build waits for others'.
  `deployments.list` asks it and `project_deployments.rs` at once.
