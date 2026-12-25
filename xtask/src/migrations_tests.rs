use std::path::Path;

use super::{edit, numbering, problems, shape};

const WHY: &str = "-- What this is for.\n";

fn refused(sql: &str) -> Vec<String> {
    problems("0061_next.sql", &format!("{WHY}{sql}"))
}

#[test]
fn passes_the_repos_own_migrations() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    assert_eq!(shape(&root), Vec::<String>::new());
}

#[test]
fn passes_what_only_widens_what_the_release_before_may_do() {
    for sql in [
        "CREATE TABLE blobs (id text PRIMARY KEY, size bigint NOT NULL);\nCREATE UNIQUE INDEX blobs_by_size ON blobs (size);",
        "ALTER TABLE jobs ADD COLUMN command text;",
        "ALTER TABLE api_tokens ADD COLUMN team text NOT NULL DEFAULT 'team_default';",
        "ALTER TABLE jobs ALTER COLUMN repo DROP NOT NULL;",
        "ALTER TABLE jobs DROP CONSTRAINT jobs_kind_check;\nALTER TABLE jobs ADD CONSTRAINT jobs_kind_check CHECK (kind IN ('build', 'run'));",
        "ALTER TABLE projects\n    ADD COLUMN a integer,\n    ADD COLUMN b integer,\n    ADD CONSTRAINT whole CHECK ((a IS NULL) = (b IS NULL));",
        "ALTER TABLE jobs ADD COLUMN pending_key text;\nCREATE UNIQUE INDEX jobs_one_pending ON jobs (pending_key) WHERE state = 'queued';",
        "CREATE INDEX projects_by_repo ON projects (repo);\nDROP INDEX IF EXISTS projects_old;",
        "UPDATE jobs SET environment = 'preview' WHERE environment IS NULL;",
    ] {
        assert_eq!(refused(sql), Vec::<String>::new(), "{sql}");
    }
}

#[test]
fn refuses_each_statement_that_narrows_what_the_release_before_may_do() {
    for (sql, why) in [
        ("DROP TABLE old_things;", "drops what the release before reads"),
        ("ALTER TABLE jobs DROP COLUMN repo;", "drops a column"),
        ("ALTER TABLE jobs RENAME COLUMN repo TO repository;", "renames"),
        ("ALTER TABLE jobs RENAME TO work;", "renames"),
        ("ALTER TABLE jobs ALTER COLUMN size TYPE bigint;", "changes a column's type"),
        ("ALTER TABLE jobs ALTER COLUMN size SET DATA TYPE bigint;", "changes a column's type"),
        ("ALTER TABLE jobs ALTER COLUMN repo SET NOT NULL;", "makes a column required"),
        ("TRUNCATE jobs;", "empties a table"),
        ("ALTER TABLE jobs ADD COLUMN owner text NOT NULL;", "adds a required column with no default"),
        ("ALTER TABLE jobs ADD COLUMN a text, ADD COLUMN owner text NOT NULL;", "adds a required column"),
        ("ALTER TABLE jobs ADD CONSTRAINT short CHECK (length(repo) < 100);", "adds a constraint"),
        ("CREATE UNIQUE INDEX jobs_by_repo ON jobs (repo);", "makes rows unique"),
    ] {
        let found = refused(sql);
        assert!(
            found.len() == 1 && found[0].contains(why) && found[0].contains("-- contract:"),
            "{sql}: {found:?}"
        );
    }
}

#[test]
fn reads_past_comments_and_case_to_the_statement() {
    let found = refused("alter table jobs -- the old name\n  drop column repo; -- gone");
    assert!(found.len() == 1 && found[0].contains("drops a column"), "{found:?}");
    assert_eq!(
        refused("-- ALTER TABLE jobs DROP COLUMN repo;\nALTER TABLE jobs ADD COLUMN x text;"),
        Vec::<String>::new()
    );
    let found =
        refused("ALTER TABLE jobs ADD COLUMN x text DEFAULT '--'; ALTER TABLE jobs DROP COLUMN repo;");
    assert!(found.len() == 1 && found[0].contains("drops a column"), "{found:?}");
}

#[test]
fn lets_a_contract_migration_narrow_once_it_says_which_release_stopped_needing_it() {
    let sql = "-- The repo column, unread since 0.4.0.\n-- contract: 0.4.0 reads `repository` alone\nALTER TABLE jobs DROP COLUMN repo;";
    assert_eq!(problems("0061_drop_repo.sql", sql), Vec::<String>::new());
    let unsaid = "-- The repo column.\n-- contract:\nALTER TABLE jobs DROP COLUMN repo;";
    assert_eq!(problems("0061_drop_repo.sql", unsaid).len(), 1);
}

/// The first is the review's of #1222: where 0400 makes `x` and is merged first, an empty database keeps it and a live
/// one drops it.
#[test]
fn refuses_a_statement_that_does_nothing_when_something_is_missing_or_there() {
    const SAID: &str = "a live database runs migrations in the order they were merged";
    for (sql, words) in [
        ("DROP INDEX IF EXISTS x;", "IF EXISTS"),
        ("-- contract: 0.4.0 reads no old_things\nDROP TABLE IF EXISTS old_things;", "IF EXISTS"),
        ("ALTER TABLE jobs ADD COLUMN IF NOT EXISTS command text;", "IF NOT EXISTS"),
        ("create or\n  replace view busy AS SELECT 1;", "CREATE OR REPLACE"),
    ] {
        let text = format!("{WHY}{sql}");
        let found = problems("0317_next.sql", &text);
        assert!(
            found.len() == 1 && found[0].contains(SAID) && found[0].contains(&format!("says `{words}`")),
            "{sql}: {found:?}"
        );
        for old in ["0061_next.sql", "0135_next.sql"] {
            assert_eq!(problems(old, &text), Vec::<String>::new(), "{old}: {sql}");
        }
    }
    for sql in [
        "INSERT INTO kinds (name) SELECT 'run' WHERE NOT EXISTS (SELECT 1 FROM kinds WHERE name = 'run');",
        "UPDATE jobs SET state = 'done' WHERE ended OR replace(state, ' ', '') = 'done';",
        "-- DROP INDEX IF EXISTS x;\nDROP INDEX x; /* CREATE OR REPLACE */",
    ] {
        assert_eq!(problems("0317_next.sql", &format!("{WHY}{sql}")), Vec::<String>::new(), "{sql}");
    }
}

#[test]
fn asks_each_migration_to_say_first_what_it_is_for() {
    let found = problems("0061_next.sql", "\nALTER TABLE jobs ADD COLUMN x text;\n");
    assert!(found.len() == 1 && found[0].contains("first line"), "{found:?}");
}

#[test]
fn holds_names_to_four_digits_and_the_first_numbers_to_one_each_from_one() {
    assert_eq!(numbering(&["0001_initial.sql", "0002_env.sql"], 2), Vec::<String>::new());
    let missing = numbering(&["0001_initial.sql", "0003_env.sql"], 3);
    assert!(missing.len() == 1 && missing[0].contains("0002 is missing"), "{missing:?}");
    let last = numbering(&["0001_initial.sql", "0317_processor_kinds.sql"], 2);
    assert!(last.len() == 1 && last[0].contains("0002 is missing"), "{last:?}");
    let twice = numbering(&["0001_initial.sql", "0002_env.sql", "0002_teams.sql"], 2);
    assert!(twice.len() == 1 && twice[0].contains("0002 is there twice"), "{twice:?}");
    for bad in [
        "001_initial.sql",
        "0001-initial.sql",
        "0001_Initial.sql",
        "0001_initial.SQL",
        "README.md",
        "0001_.sql",
    ] {
        assert!(numbering(&[bad], 1).iter().any(|p| p.contains("NNNN_words.sql")), "{bad}");
    }
}

/// #432, #436 and #438 were open at once and each took 0115, the next number there was.
#[test]
fn takes_a_new_migrations_number_from_its_issue_and_never_the_next_in_the_row() {
    const TAKES: &str = "a new migration takes the number of its issue, or of its pull request (decision 0112), so that \
                         two open pull requests never take the same one";
    let row: Vec<String> = (1..=114).map(|number| format!("{number:04}_words.sql")).collect();
    let with = |new: &[&'static str], last| {
        numbering(&row.iter().map(String::as_str).chain(new.iter().copied()).collect::<Vec<_>>(), last)
    };
    let of_issues = ["0297_edge_routes.sql", "0299_edge_address_said.sql", "0317_processor_kinds.sql"];
    assert_eq!(with(&of_issues, 114), Vec::<String>::new());
    for (new, last) in [
        (&["0115_edge_routes.sql", "0115_processor_kinds.sql"][..], 115),
        (&["0317_edge_routes.sql", "0317_processor_kinds.sql"], 114),
        (&["0115_edge_routes.sql"], 114),
        (&["0199_edge_routes.sql"], 114),
        (&["0000_edge_routes.sql"], 114),
    ] {
        let found = with(new, last);
        assert!(found.len() == 1 && found[0].contains(TAKES), "{new:?}: {found:?}");
    }
}

#[test]
fn refuses_a_migration_the_base_has_that_was_edited_or_removed() {
    let edited = edit("M\tcrates/adapters/postgres/migrations/0003_revision_warnings.sql", "abc123").unwrap();
    assert!(edited.contains("0003_revision_warnings.sql is edited, but abc123 has it"), "{edited}");
    assert!(
        edit("D\tcrates/adapters/postgres/migrations/0003_x.sql", "main").unwrap().contains("is removed")
    );
    assert_eq!(edit("A\tcrates/adapters/postgres/migrations/0061_next.sql", "main"), None);
}
