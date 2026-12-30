//! What a server needs to run Postgres, back it up and restore it. An app that is linked signs in as `weft`, which owns
//! the database `neondb` and is no superuser: a superuser runs programs in the container (`COPY ... FROM PROGRAM`).
//!
//! `weft` may set nearly every setting for its own role and for its database. None of them reaches the session that dumps or
//! the one that restores, but for those that only say how a value is written: each has the server's own value, set where
//! Postgres looks first (decision 2050), so nothing here names the settings that do harm. And a restore changes nothing of
//! the database but its data. `weft-adapter-postgres` holds both on a real Postgres.

use super::template::{
    Dumps, EnvExport, HealthCheck, ImageFile, Pattern, RestoreBy, RuntimeSpec, Variable, VariableValue,
};
use crate::AppLimits;

pub(super) const EXPORTS: &[EnvExport] = &[EnvExport {
    name: "DATABASE_URL",
    summary: "Postgres connection URL for the linked project",
    value: Pattern("postgres://weft:{password}@{host}:{port}/neondb"),
}];

pub(super) const RUNTIME: RuntimeSpec = RuntimeSpec {
    image: "postgres:16-alpine",
    port: 5432,
    command: &["sh", "/etc/weft/start.sh", "-c", "hba_file=/etc/weft/pg_hba.conf"],
    health: HealthCheck::Tcp { port: 5432 },
    data: "/var/lib/postgresql/data",
    variables: &[
        // The superuser's too, until the first start's file takes it away: the image does not start without one.
        Variable { name: "POSTGRES_PASSWORD", value: VariableValue::Password },
        Variable { name: "POSTGRES_INITDB_ARGS", value: VariableValue::Text("--auth-host=scram-sha-256") },
    ],
    files: &[
        ImageFile { path: "/etc/weft/pg_hba.conf", contents: WHO_MAY_CONNECT },
        ImageFile { path: "/etc/weft/start.sh", contents: START },
        ImageFile { path: "/docker-entrypoint-initdb.d/weft.sh", contents: FIRST_START },
        ImageFile { path: "/etc/weft/restore.sh", contents: RESTORE },
        ImageFile { path: "/etc/weft/keep-password.sh", contents: KEEP_PASSWORD },
    ],
    limits: AppLimits { memory_mb: 512, cpu_millis: 1000, pids: 256 },
    dumps: Some(Dumps {
        // As a role that `weft` cannot change and that no policy hides rows from.
        write: &[
            Pattern("pg_dump"),
            Pattern("--username=weft_dump"),
            Pattern("--format=custom"),
            Pattern("--file={path}"),
            Pattern("neondb"),
        ],
        restore: RestoreBy::Run(&[Pattern("sh"), Pattern("/etc/weft/restore.sh"), Pattern("{path}")]),
    }),
};

/// In place of the image's own, which lets anybody in from 127.0.0.1, where the router's connections come from. The
/// superuser is refused with the right password too: until the first start has finished, that is the service's.
const WHO_MAY_CONNECT: &str = "\
local all all trust
host all postgres all reject
host all all all scram-sha-256
";

/// The image runs the first start's file only where there is no `PG_VERSION` yet, so one stopped halfway would be served
/// with no role `weft`. The mark is that file's last step. What keeps the password goes on beside Postgres, as its child.
const START: &str = r#"# Starts Postgres, unless its first start did not finish. Written by Weft.
set -e
if [ -e "$PGDATA/PG_VERSION" ] && [ ! -e "$PGDATA/weft-first-start-done" ]; then
    echo "The first start of this database did not finish, so it is not served." >&2
    exit 1
fi
sh /etc/weft/keep-password.sh &
exec docker-entrypoint.sh postgres "$@"
"#;

/// All linked projects sign in as `weft`, which may change its own password, and may shut the database it owns or set what
/// ends every session. This undoes it, at each start and within a minute (decisions 2377 and 2379,
/// `specs/tla/ServicePassword.tla` and `ServiceShut.tla`): the password is the one in `DATABASE_URL` again, the database
/// lets `weft` in, and of the settings only those stay that a restore leaves to the app, and `search_path`.
///
/// It writes only where Postgres no longer keeps what it wrote itself, and reads that before its transaction ends: read
/// later, a change of the app's could be taken for its own. It signs in to `postgres`, which is not the app's, as the
/// superuser, for whom Postgres keeps connections free. Postgres logs a statement that fails, the password in it, unless it
/// is told not to.
///
/// Before it writes it ends every session of `weft` that came over the network: all are told, then each is waited for.
/// Postgres goes on with a statement whose client is gone, so an app that was unlinked could go on changing the password, or
/// hold the role's row. The first try after a start ends none, as the apps have just come back and nothing says that one
/// changed the password; `again` stands for what is kept once an app was in the way of that try.
///
/// A setting is taken out of the table Postgres keeps them in: `RESET` refuses some that `weft` may set, such as
/// `transaction_read_only`, and one refusal would undo the whole transaction, the password with it, at every try.
///
/// A session keeps the settings it began with, so where one was taken away they end after that too. Postgres lists a session
/// only once it has read them; until then it has a lock on its database, by which it is found. `again` is said before, by a
/// shell, as what `psql` prints itself is lost where that is killed: the next try then ends them.
///
/// A restore shuts the database itself while it puts the new one in its place, so there is no try while one runs: both lock
/// the same file, which no app reaches, and the kernel unlocks it once all of a killed restore is gone.
///
/// Postgres takes a child that ends with an error for a crash of its own and ends every session, so this ends with none,
/// also where the shell cannot start a program and gives up.
///
/// It ends sessions only for what was done to the role or the database: `psql` ends with 3 where a statement failed, as one
/// does that waited for the role's row, and with 2 where the connection was cut off. The first start's own server listens
/// on no port, so asking over the network waits for the one that stays.
const KEEP_PASSWORD: &str = r#"# Undoes what a linked app did to keep the others out. Written by Weft.
trap 'exit 0' EXIT
kept=
# Prints what Postgres keeps of the password, where something had to be written.
set_back() {
    KEPT=$kept flock -n "$PGDATA/weft-first-start-done" \
        psql --username=postgres --dbname=postgres --no-psqlrc --quiet --tuples-only --no-align \
        --set=ON_ERROR_STOP=1 <<'SQL'
SET log_min_error_statement = panic;
SET statement_timeout = '10s';
\getenv password POSTGRES_PASSWORD
\getenv kept KEPT
SELECT coalesce(string_agg(undo, '; '), '') AS undoes, coalesce(bool_or(setting), false) AS sets FROM (
    SELECT 'ALTER DATABASE neondb ALLOW_CONNECTIONS true CONNECTION LIMIT -1', false FROM pg_database
        WHERE datname = 'neondb' AND (datconnlimit > -1 OR datconnlimit = -1 AND NOT datallowconn)
    UNION ALL
    SELECT 'GRANT CONNECT ON DATABASE neondb TO weft', false FROM pg_database
        WHERE datname = 'neondb' AND NOT has_database_privilege('weft', oid, 'CONNECT')
    UNION ALL
    SELECT format('UPDATE pg_db_role_setting SET setconfig = ARRAY(SELECT it FROM unnest(setconfig) AS it
            WHERE split_part(it, ''='', 1) <> %L) WHERE setdatabase = %s AND setrole = %s', name, setdatabase, setrole), true
        FROM pg_db_role_setting LEFT JOIN pg_database ON setdatabase = pg_database.oid
            LEFT JOIN pg_roles ON setrole = pg_roles.oid,
            unnest(setconfig) AS setting, split_part(setting, '=', 1) AS name
        WHERE (rolname = 'weft' AND setdatabase = 0 OR datname = 'neondb' AND (setrole = 0 OR rolname = 'weft'))
            AND name NOT IN ('search_path')
            AND name NOT IN ('DateStyle', 'IntervalStyle', 'TimeZone', 'bytea_output', 'default_text_search_config',
        'extra_float_digits', 'lc_numeric', 'lc_time', 'timezone_abbreviations', 'xmlbinary')
    ) AS wrong (undo, setting) \gset
SELECT rolpassword IS DISTINCT FROM :'kept' OR :'undoes' <> '' AS changed, :'kept' <> '' AS by_an_app
    FROM pg_authid WHERE rolname = 'weft' \gset
\set theirs '(SELECT pid FROM pg_stat_activity WHERE usename = ''weft'' AND client_addr IS NOT NULL'
\set theirs :theirs ' UNION SELECT pid FROM pg_locks, pg_database WHERE classid = ''pg_database''::regclass'
\set theirs :theirs ' AND objid = oid AND datname = ''neondb'' AND mode = ''RowExclusiveLock'') AS theirs'
\if :changed
\if :sets
\! echo again
\endif
\if :by_an_app
SELECT pg_terminate_backend(pid) FROM :theirs \g /dev/null
SELECT pg_terminate_backend(pid, 5000) FROM :theirs \g /dev/null
\endif
BEGIN;
ALTER ROLE weft PASSWORD :'password';
:undoes;
DELETE FROM pg_db_role_setting WHERE setconfig = '{}';
SELECT rolpassword AS wrote FROM pg_authid WHERE rolname = 'weft' \gset
COMMIT;
\if :sets
SELECT pg_terminate_backend(pid) FROM :theirs \g /dev/null
SELECT pg_terminate_backend(pid, 5000) FROM :theirs \g /dev/null
\endif
\echo :wrote
\endif
SQL
}
until pg_isready --quiet --host=127.0.0.1 --username=weft --dbname=neondb; do
    sleep 1
done
while :; do
    said=$(set_back)
    [ $? -ne 3 ] || said=${said:-${kept:-again}}
    for kept in $said; do :; done
    sleep 30
done
"#;

/// Read by the image's entrypoint while Postgres answers on the container's own socket alone. `weft_dump` has no password,
/// so that socket is its only way in, and `weft` is no member of it.
///
/// A role's settings go before its database's, so `weft_dump` has all that a user may set, as the server has it. The three
/// left out are of one transaction: Postgres sets them anew when one begins. `role` is in no list Postgres gives. With
/// `lo_compat_privileges` it reads a large object the app has taken from itself, which `pg_read_all_data` does not cover.
const FIRST_START: &str = r#"# Makes the role and the database a linked app uses. Written by Weft.
set -e
psql --username=postgres --dbname=postgres --no-psqlrc --quiet --set=ON_ERROR_STOP=1 <<'SQL'
\getenv password POSTGRES_PASSWORD
CREATE ROLE weft LOGIN NOSUPERUSER NOCREATEDB NOCREATEROLE NOREPLICATION PASSWORD :'password';
CREATE ROLE weft_dump LOGIN NOSUPERUSER NOCREATEDB NOCREATEROLE NOREPLICATION BYPASSRLS
    IN ROLE weft, pg_read_all_data;
CREATE DATABASE neondb OWNER weft;
BEGIN;
SELECT format('ALTER ROLE weft_dump SET %I FROM CURRENT', name) FROM pg_settings WHERE context = 'user'
    AND name NOT IN ('transaction_deferrable', 'transaction_isolation', 'transaction_read_only') \gexec
ALTER ROLE weft_dump SET role = 'none';
ALTER ROLE weft_dump SET lo_compat_privileges = on;
COMMIT;
ALTER ROLE postgres PASSWORD NULL;
SQL
touch "$PGDATA/weft-first-start-done"
"#;

/// The dump goes into a database of its own, as `weft`, and that takes the old one's name once it is whole: both renames in
/// one transaction. Nobody may connect to the old one meanwhile, as a rename waits for the last to leave, and the app's
/// sessions end before that is said, as one with a change to the database open holds it up. The app may have dropped its
/// database, which its owner can, so nothing here needs the old one to be there, or made it a template, which cannot be
/// dropped. `tidy` also puts right what a restore that was killed left, which is all this does where there is no dump. First
/// it ends that restore's sessions and waits for them: Postgres goes on with a statement whose client is gone, and a
/// database being made then is in no list yet.
///
/// What is set for a role in one database goes before all else, so `weft` has the server's own settings in the new one, as
/// `weft_dump` has them, until it takes the old one's name. Those left out only say how a value is written, never how the
/// dump is read, so there the app's own hold, copied from the old one: a day in a materialized view stays that day.
/// `lc_monetary` is not one of them: a sum of money in the dump is read by it.
///
/// Materialized views are filled last, in a session of their own: a setting may name what only the dump brings, such as a
/// text search configuration, and Postgres looks for that when a session begins. Policies are on again by then, so a view
/// gets the rows its owner sees (`--enable-row-security`), where the restore would fail. Tables are filled before, whole.
///
/// From its first step to its last it has the lock without which `KEEP_PASSWORD` sets nothing back.
///
/// The swap carries over all that is the database's own and in no dump: its settings, limit, comment and rights, which are
/// what `pg_dump --create` writes of one. The rows of settings are moved as they are, as Postgres has no function that
/// writes one as a statement.
const RESTORE: &str = r#"# Puts the dump at $1 in the place of the database. Written by Weft.
set -e
exec 9<"$PGDATA/weft-first-start-done"
flock 9
dump=$1
export PGAPPNAME=neondb_restore
as_postgres() {
    psql --username=postgres --dbname=postgres --no-psqlrc --quiet --output=/dev/null --set=ON_ERROR_STOP=1
}
tidy() {
    as_postgres <<'SQL'
SET client_min_messages = warning;
SELECT pg_terminate_backend(pid, 20000) FROM pg_stat_activity
    WHERE application_name = 'neondb_restore' AND pid <> pg_backend_pid();
SELECT 'ALTER DATABASE neondb ALLOW_CONNECTIONS true' FROM pg_database WHERE datname = 'neondb' AND NOT datallowconn \gexec
SELECT format('ALTER DATABASE %I IS_TEMPLATE false', datname)
    FROM pg_database WHERE datname IN ('neondb_new', 'neondb_old') \gexec
DROP DATABASE IF EXISTS neondb_new WITH (FORCE);
DROP DATABASE IF EXISTS neondb_old WITH (FORCE);
SQL
}
# Reads what the sed script $1 leaves of the dump's list.
read_dump() {
    printf '%s\n' "$list" | sed "$1" |
        pg_restore --username=weft --dbname=neondb_new --no-owner --exit-on-error --single-transaction \
            --enable-row-security --use-list=/dev/stdin "$dump"
}
if [ ! -e "$dump" ]; then
    tidy
    echo "There is no dump to restore." >&2
    exit 66
fi
list=$(pg_restore --list "$dump")
views='/^[0-9]*; [0-9]* [0-9]* MATERIALIZED VIEW DATA /'
tidy
trap tidy EXIT
as_postgres <<'SQL'
CREATE DATABASE neondb_new OWNER weft TEMPLATE template0;
BEGIN;
INSERT INTO pg_db_role_setting (setdatabase, setrole, setconfig)
    SELECT new.oid, setrole, setconfig FROM pg_db_role_setting, pg_database AS old, pg_database AS new
    WHERE setdatabase = old.oid AND old.datname = 'neondb' AND new.datname = 'neondb_new';
SELECT format('ALTER ROLE weft IN DATABASE neondb_new SET %I FROM CURRENT', name) FROM pg_settings WHERE context = 'user'
    AND name NOT IN ('transaction_deferrable', 'transaction_isolation', 'transaction_read_only')
    AND name NOT IN ('DateStyle', 'IntervalStyle', 'TimeZone', 'bytea_output', 'default_text_search_config',
        'extra_float_digits', 'lc_numeric', 'lc_time', 'timezone_abbreviations', 'xmlbinary') \gexec
ALTER ROLE weft IN DATABASE neondb_new SET role = 'none';
COMMIT;
SQL
read_dump "${views}d"
read_dump "${views}!d"
as_postgres <<'SQL'
SELECT pg_terminate_backend(pid) FROM pg_stat_activity WHERE usename = 'weft';
SELECT 'ALTER DATABASE neondb ALLOW_CONNECTIONS false' FROM pg_database WHERE datname = 'neondb' \gexec
SELECT pg_terminate_backend(pid) FROM pg_stat_activity WHERE datname IN ('neondb', 'neondb_new');
BEGIN;
DELETE FROM pg_db_role_setting USING pg_database WHERE setdatabase = oid AND datname = 'neondb_new';
UPDATE pg_db_role_setting SET setdatabase = new.oid FROM pg_database AS old, pg_database AS new
    WHERE setdatabase = old.oid AND old.datname = 'neondb' AND new.datname = 'neondb_new';
SELECT format('ALTER DATABASE neondb_new CONNECTION LIMIT %s IS_TEMPLATE %s', datconnlimit, datistemplate::text),
    format('COMMENT ON DATABASE neondb_new IS %L', shobj_description(oid, 'pg_database'))
    FROM pg_database WHERE datname = 'neondb' \gexec
SELECT 'REVOKE ALL ON DATABASE neondb_new FROM PUBLIC, weft'
    FROM pg_database WHERE datname = 'neondb' AND datacl IS NOT NULL \gexec
SELECT format('GRANT %s ON DATABASE neondb_new TO %s %s', privilege_type,
        CASE grantee WHEN 0 THEN 'PUBLIC' ELSE grantee::regrole::text END,
        CASE WHEN is_grantable THEN 'WITH GRANT OPTION' END)
    FROM pg_database, aclexplode(datacl) WHERE datname = 'neondb' \gexec
SELECT 'ALTER DATABASE neondb RENAME TO neondb_old' FROM pg_database WHERE datname = 'neondb' \gexec
ALTER DATABASE neondb_new RENAME TO neondb;
COMMIT;
SQL
"#;
