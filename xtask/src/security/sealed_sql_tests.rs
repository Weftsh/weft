use super::*;

fn beside(sql: &str) -> Vec<(String, String)> {
    together(sql).into_iter().map(|(sealed, others)| (sealed, others.join(" "))).collect()
}

/// The webhook store's `update`, as it was when a rotated secret could be put back (#83).
const WEBHOOK: &str = "UPDATE webhook_endpoints SET url = $3, events = $4::text[], enabled = $5, sealed_secret = $6, \
                       updated_at = $7 WHERE team = $1 AND id = $2";

fn a_file(file: &str, sql: &str) -> Code {
    (format!("{ADAPTER}{file}"), format!("fn update() {{ let _ = b'\"'; sqlx::query(\"{sql}\") }}"))
}

#[test]
fn refuses_a_change_that_puts_back_the_secret_it_read() {
    let problems = shape(&[a_file("webhooks.rs", WEBHOOK)]);
    assert_eq!(problems.len(), 1, "{problems:?}");
    let told = "crates/adapters/postgres/src/webhooks.rs: an UPDATE writes sealed_secret together with url, events, \
                enabled: ";
    assert!(problems[0].starts_with(told), "{problems:?}");
    assert!(problems[0].contains("Leave sealed_secret out of it"), "it says what to do: {problems:?}");
}

#[test]
fn reads_an_update_however_it_is_written() {
    let one = |others: &str| vec![("sealed_token".to_owned(), others.to_owned())];
    let written = [
        ("UPDATE t SET (url, sealed_token) = ($1, $2) WHERE id = $3", "url"),
        ("WITH u AS (UPDATE t SET sealed_token = $1, url = $2) SELECT 1 FROM u", "url"),
        ("UPDATE ONLY weft.t AS a SET n = (SELECT x, y FROM z), sealed_token = $1 RETURNING id, n", "n"),
        ("UPDATE t SET size = $2, sealed_token = o.b FROM o WHERE o.id = t.id", "size"),
        ("UPDATE t SET note = 'sealed_token = $1', -- a \" alone\n sealed_token = $2", "note"),
        ("DELETE FROM a; update t set sealed_token=$1, url=$2", "url"),
        // A `WHERE` that also matches a row holding something else is no compare-and-set.
        ("UPDATE t SET url = $1, sealed_token = $2 WHERE sealed_token = $3 OR id = $4", "url"),
        ("UPDATE t SET url = $1, sealed_token = $2 WHERE sealed_token IS NOT NULL", "url"),
    ];
    for (sql, others) in written {
        assert_eq!(beside(sql), one(others), "{sql}");
    }
}

#[test]
fn lets_be_what_cannot_put_an_old_secret_back() {
    let fine = [
        // A secret replaced, sealed again, and a key pair swapped.
        "UPDATE webhook_endpoints SET sealed_secret = $3, updated_at = $4 WHERE team = $1 AND id = $2",
        "UPDATE env_vars SET sealed = $5 WHERE project = $1 AND name = $2 AND target = $3 AND sealed = $4",
        "UPDATE server_connections SET public_key = $4, sealed_key = $5 WHERE id = $1 AND team = $2",
        // Only while the row holds what was read, and a secret taken away.
        "UPDATE t SET url = $1, sealed_token = $2 WHERE id = $3 AND sealed_token = $4",
        "UPDATE t SET status = $1, sealed_token = NULL WHERE id = $2",
        // The rest of the row alone, however it speaks of the secret.
        "UPDATE t SET url = $3, enabled = $4 WHERE id = $1 RETURNING sealed_token",
        "UPDATE t SET note = 'sealed_token = $1, url = $2', url = $1 WHERE id = $3",
        "UPDATE t SET unsealed = $1, url = $2 WHERE id = $3",
        // Connecting again replaces the secret on purpose; a lock and a table's own words change nothing.
        "INSERT INTO t (team, sealed_token) VALUES ($1, $2) ON CONFLICT (team) DO UPDATE SET sealed_token = \
         EXCLUDED.sealed_token, region = EXCLUDED.region",
        "SELECT sealed_token FROM t WHERE id = $1 FOR UPDATE",
        "Could not update what is sealed: set one, or two, first",
    ];
    for sql in fine {
        assert_eq!(beside(sql), [], "{sql}");
    }
    let elsewhere = ("crates/adapters/fakes/src/webhooks.rs".to_owned(), a_file("webhooks.rs", WEBHOOK).1);
    assert_eq!(shape(&[elsewhere]), Vec::<String>::new(), "the adapter alone speaks to Postgres");
}
