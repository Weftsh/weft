//! What a server needs to run Postgres, back it up and restore it. An app that is linked signs in as `weft`, which owns
//! the database `neondb` and is no superuser: a superuser runs programs in the container (`COPY ... FROM PROGRAM`).
//!
//! `weft` may change settings of its own role and of its database, and leave a transaction open. The dump and the restore
//! set or end whatever of that would stop them (decision 2050). `weft-adapter-postgres` runs both on a real Postgres.

use super::template::{
    Dumps, EnvExport, HealthCheck, ImageFile, Pattern, Restore, RuntimeSpec, Variable, VariableValue,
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
    ],
    limits: AppLimits { memory_mb: 512, cpu_millis: 1000, pids: 256 },
    dumps: Some(Dumps {
        // As a role that `weft` cannot change and that no policy hides rows from. The app may change the database's settings, so
        // the two that stop a dump are set here.
        write: &[
            Pattern("env"),
            Pattern("PGOPTIONS=-c local_preload_libraries= -c role=none"),
            Pattern("pg_dump"),
            Pattern("--username=weft_dump"),
            Pattern("--format=custom"),
            Pattern("--file={path}"),
            Pattern("neondb"),
        ],
        restore: Restore::Run(&[Pattern("sh"), Pattern("/etc/weft/restore.sh"), Pattern("{path}")]),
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
/// with no role `weft`. The mark is that file's last step.
const START: &str = r#"# Starts Postgres, unless its first start did not finish. Written by Weft.
set -e
if [ -e "$PGDATA/PG_VERSION" ] && [ ! -e "$PGDATA/weft-first-start-done" ]; then
    echo "The first start of this database did not finish, so it is not served." >&2
    exit 1
fi
exec docker-entrypoint.sh postgres "$@"
"#;

/// Read by the image's entrypoint while Postgres answers on the container's own socket alone. `weft_dump` has no password,
/// so that socket is its only way in, and `weft` is no member of it.
const FIRST_START: &str = r#"# Makes the role and the database a linked app uses. Written by Weft.
set -e
psql --username=postgres --dbname=postgres --no-psqlrc --quiet --set=ON_ERROR_STOP=1 <<'SQL'
\getenv password POSTGRES_PASSWORD
CREATE ROLE weft LOGIN NOSUPERUSER NOCREATEDB NOCREATEROLE NOREPLICATION PASSWORD :'password';
CREATE ROLE weft_dump LOGIN NOSUPERUSER NOCREATEDB NOCREATEROLE NOREPLICATION BYPASSRLS
    IN ROLE weft, pg_read_all_data;
CREATE DATABASE neondb OWNER weft;
ALTER ROLE postgres PASSWORD NULL;
SQL
touch "$PGDATA/weft-first-start-done"
"#;

/// The dump goes into a database of its own, as `weft`, and that takes the old one's name once it is whole: both renames in
/// one transaction. Nobody may connect to the old one meanwhile, as a rename waits for the last to leave, and the app's
/// sessions end before that is said, as one with a change to the database open holds it up. The app may have dropped its
/// database, which its owner can, so nothing here needs the old one to be there, or made it a template, which cannot be
/// dropped. `tidy` also puts right what a restore that was killed left.
///
/// Policies are on again when a materialized view is filled, last of all: it gets the rows its owner sees
/// (`--enable-row-security`), where the restore would fail. Tables are filled before that, whole.
const RESTORE: &str = r#"# Puts the dump at $1 in the place of the database. Written by Weft.
set -e
as_postgres() {
    psql --username=postgres --dbname=postgres --no-psqlrc --quiet --output=/dev/null --set=ON_ERROR_STOP=1
}
tidy() {
    as_postgres <<'SQL'
SET client_min_messages = warning;
SELECT 'ALTER DATABASE neondb ALLOW_CONNECTIONS true' FROM pg_database WHERE datname = 'neondb' AND NOT datallowconn \gexec
SELECT format('ALTER DATABASE %I IS_TEMPLATE false', datname)
    FROM pg_database WHERE datname IN ('neondb_new', 'neondb_old') \gexec
DROP DATABASE IF EXISTS neondb_new WITH (FORCE);
DROP DATABASE IF EXISTS neondb_old WITH (FORCE);
SQL
}
tidy
trap tidy EXIT
echo 'CREATE DATABASE neondb_new OWNER weft TEMPLATE template0;' | as_postgres
PGOPTIONS='-c local_preload_libraries= -c default_transaction_read_only=off' \
    pg_restore --username=weft --dbname=neondb_new --no-owner --exit-on-error --single-transaction \
    --enable-row-security "$1"
as_postgres <<'SQL'
SELECT pg_terminate_backend(pid) FROM pg_stat_activity WHERE usename = 'weft';
SELECT 'ALTER DATABASE neondb ALLOW_CONNECTIONS false' FROM pg_database WHERE datname = 'neondb' \gexec
SELECT pg_terminate_backend(pid) FROM pg_stat_activity WHERE datname IN ('neondb', 'neondb_new');
BEGIN;
SELECT 'ALTER DATABASE neondb RENAME TO neondb_old' FROM pg_database WHERE datname = 'neondb' \gexec
ALTER DATABASE neondb_new RENAME TO neondb;
COMMIT;
SQL
"#;
