use super::{WITH_SEALED, is_sealed, problems_in, set_columns, update_set_positions};
use crate::team_sql::tokens;

#[test]
fn sealed_column_names() {
    assert!(is_sealed("sealed"));
    assert!(is_sealed("sealed_secret"));
    assert!(is_sealed("sealed_token"));
    assert!(is_sealed("sealed_key"));
    assert!(!is_sealed("unsealed"));
    assert!(!is_sealed("body"));
    assert!(!is_sealed("updated_at"));
}

#[test]
fn secret_rotation_and_reseal_are_fine() {
    assert!(
        problems_in(
            "webhooks.rs",
            "UPDATE webhook_endpoints SET sealed_secret = $3, updated_at = $4 WHERE team = $1 AND id = $2",
        )
        .is_empty()
    );
    assert!(problems_in(
        "sealed.rs",
        "UPDATE webhook_endpoints SET sealed_secret = $4 WHERE team = $1 AND id = $2 AND sealed_secret = $3",
    )
    .is_empty());
    assert!(
        problems_in(
            "servers.rs",
            "UPDATE server_connections SET public_key = $4, sealed_key = $5 WHERE id = $1 AND team = $2",
        )
        .is_empty()
    );
}

#[test]
fn metadata_beside_sealed_is_refused() {
    let problems = problems_in(
        "webhooks.rs",
        "UPDATE webhook_endpoints SET url = $3, events = $4::text[], enabled = $5, sealed_secret = $6, \
         updated_at = $7 WHERE team = $1 AND id = $2",
    );
    assert_eq!(problems.len(), 1, "{problems:?}");
    assert!(problems[0].contains("sealed_secret"), "{problems:?}");
    assert!(problems[0].contains("url"), "{problems:?}");
    assert!(problems[0].contains("enabled"), "{problems:?}");
    assert!(problems[0].contains("PR #83"), "{problems:?}");
}

#[test]
fn do_update_upsert_is_ignored() {
    assert!(
        problems_in(
            "storage.rs",
            "INSERT INTO storage_connections (team, sealed_secret) VALUES ($1, $2) \
         ON CONFLICT (team) DO UPDATE SET sealed_secret = EXCLUDED.sealed_secret, access_key = $3",
        )
        .is_empty()
    );
}

#[test]
fn for_update_and_on_update_are_not_mutations() {
    assert!(problems_in("jobs.rs", "SELECT id FROM jobs WHERE due <= $1 FOR UPDATE SKIP LOCKED",).is_empty());
    assert!(update_set_positions(&tokens("CREATE TABLE t (id int ON UPDATE CASCADE)")).is_empty());
}

#[test]
fn set_columns_skip_nested_commas_and_trailing_clauses() {
    let sql = "UPDATE t SET a = (SELECT x, y FROM z), sealed_secret = $1, updated_at = $2 \
               WHERE id = $3 RETURNING id, sealed_secret AS kept ORDER BY id LIMIT 1";
    let toks = tokens(sql);
    let cols = set_columns(&toks, update_set_positions(&toks)[0]);
    assert_eq!(cols, ["a", "sealed_secret", "updated_at"]);
}

#[test]
fn comments_and_string_literals_do_not_fake_set_columns() {
    // Unmatched quote in a comment must not flip quote parity for the rest of the file's scan; the
    // SQL literal itself is what problems_in sees. A column named only inside a string is not SET.
    let sql = "UPDATE t SET sealed_secret = $1 -- \" unmatched\n WHERE id = $2";
    assert!(problems_in("x.rs", sql).is_empty());
    let sql = "UPDATE t SET note = 'sealed_secret = $1, url = $2' WHERE id = $3";
    assert!(problems_in("x.rs", sql).is_empty(), "string body is not a SET column");
    // A real sealed column beside metadata still fails even when a string also mentions sealed names.
    let problems = problems_in(
        "x.rs",
        "UPDATE t SET note = 'sealed_secret = $1', sealed_secret = $2, url = $3 WHERE id = $4",
    );
    assert_eq!(problems.len(), 1, "{problems:?}");
    assert!(problems[0].contains("url") && problems[0].contains("note"), "{problems:?}");
}

#[test]
fn char_literals_and_raw_strings_are_scanned_by_team_sql_written() {
    // Adversarial boundary: team_sql::written skips `'"'` / `b'"'` so the SQL string still parses.
    let text = r#"
        fn go() {
            let _ = '"';
            let _ = b'"';
            let _ = sqlx::query("UPDATE webhook_endpoints SET url = $1, sealed_secret = $2 WHERE id = $3");
        }
    "#;
    let literals = crate::team_sql::written(text).literals;
    assert!(literals.iter().any(|s| s.contains("sealed_secret") && s.contains("url")));
    assert!(!problems_in("webhooks.rs", literals.iter().find(|s| s.contains("UPDATE")).unwrap()).is_empty());
}

#[test]
fn with_sealed_allowlist_is_documented() {
    assert!(WITH_SEALED.contains(&"updated_at"));
    assert!(WITH_SEALED.contains(&"public_key"));
}

#[test]
fn parenthesized_row_assignment_is_parsed() {
    let sql = "UPDATE webhook_endpoints SET (url, sealed_secret) = ($1, $2) WHERE id = $3";
    let toks = tokens(sql);
    let cols = set_columns(&toks, update_set_positions(&toks)[0]);
    assert_eq!(cols, ["url", "sealed_secret"]);
    let problems = problems_in("webhooks.rs", sql);
    assert_eq!(problems.len(), 1, "{problems:?}");
    assert!(problems[0].contains("url") && problems[0].contains("sealed_secret"), "{problems:?}");
}

#[test]
fn set_ends_at_closing_paren_for_cte_without_where() {
    // Parenthesized CTE with no WHERE: SET clause ends at the CTE's `)`.
    let sql = "WITH u AS (UPDATE t SET sealed_secret = $1, url = $2) SELECT 1 FROM u";
    let toks = tokens(sql);
    let sets = update_set_positions(&toks);
    assert_eq!(sets.len(), 1, "{sets:?}");
    let cols = set_columns(&toks, sets[0]);
    assert_eq!(cols, ["sealed_secret", "url"]);
    let problems = problems_in("x.rs", sql);
    assert_eq!(problems.len(), 1, "{problems:?}");
    assert!(problems[0].contains("url"), "{problems:?}");
}
