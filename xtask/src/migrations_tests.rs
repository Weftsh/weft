use std::path::Path;

use super::{edit, listing, numbering, problems, shape};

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
}

#[test]
fn lets_a_contract_migration_narrow_once_it_says_which_release_stopped_needing_it() {
    let sql = "-- The repo column, unread since 0.4.0.\n-- contract: 0.4.0 reads `repository` alone\nALTER TABLE jobs DROP COLUMN repo;";
    assert_eq!(problems("0061_drop_repo.sql", sql), Vec::<String>::new());
    let unsaid = "-- The repo column.\n-- contract:\nALTER TABLE jobs DROP COLUMN repo;";
    assert_eq!(problems("0061_drop_repo.sql", unsaid).len(), 1);
}

#[test]
fn asks_each_migration_to_say_first_what_it_is_for() {
    let found = problems("0061_next.sql", "\nALTER TABLE jobs ADD COLUMN x text;\n");
    assert!(found.len() == 1 && found[0].contains("first line"), "{found:?}");
}

#[test]
fn holds_names_to_four_digits_and_numbers_to_one_each_from_one() {
    assert_eq!(numbering(&["0001_initial.sql", "0002_env.sql"]), Vec::<String>::new());
    let missing = numbering(&["0001_initial.sql", "0003_env.sql"]);
    assert!(missing.len() == 1 && missing[0].contains("0002 is missing"), "{missing:?}");
    let twice = numbering(&["0001_initial.sql", "0002_env.sql", "0002_teams.sql"]);
    assert!(twice.len() == 1 && twice[0].contains("0003 is there twice"), "{twice:?}");
    for bad in [
        "001_initial.sql",
        "0001-initial.sql",
        "0001_Initial.sql",
        "0001_initial.SQL",
        "README.md",
        "0001_.sql",
    ] {
        assert!(numbering(&[bad]).iter().any(|p| p.contains("NNNN_words.sql")), "{bad}");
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

/// As it was once: renamed to 0090 for its place after `main`'s last, and still applied as 114.
#[test]
fn refuses_a_migration_listed_under_a_number_that_is_not_its_files() {
    let list = "const MIGRATIONS: &[(i32, &str, &str)] = &[
    (89, \"marketplace\", include_str!(\"../migrations/0089_marketplace.sql\")),
    (114, \"words_of_removed_servers\", include_str!(\"../migrations/0090_words_of_removed_servers.sql\")),
];";
    let names = ["0089_marketplace.sql", "0090_words_of_removed_servers.sql"];
    let found = listing(list, &names);
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(found[0].contains("0090_words_of_removed_servers.sql as 114"), "{found:?}");
    assert_eq!(listing(&list.replace("114", "90"), &names), Vec::<String>::new());
    let renamed = list.replace("114, \"words_of_removed_servers", "90, \"words");
    assert_eq!(listing(&renamed, &names).len(), 1, "its name is recorded beside its number");
}

#[test]
fn reads_the_list_of_migrations_as_code_however_it_is_laid_out() {
    let list = "const MIGRATIONS: &[(i32, &str, &str)] = &[
    // (1, \"old\", include_str!(\"../migrations/0001_old.sql\")),
    (1, \"initial\", include_str!(\"../migrations/0001_initial.sql\")), // the first
    (
        2,
        \"a_name_too_long_for_one_line\",
        include_str!(\"../migrations/0002_a_name_too_long_for_one_line.sql\"),
    ),
];";
    let names = ["0001_initial.sql", "0002_a_name_too_long_for_one_line.sql"];
    assert_eq!(listing(list, &names), Vec::<String>::new());
    let one_more = [names[0], names[1], "0003_never_listed.sql"];
    assert!(listing(list, &one_more)[0].contains("does not list 0003_never_listed.sql"));
    assert!(listing(list, &[names[1], names[0]])[0].contains("in order"));
}
