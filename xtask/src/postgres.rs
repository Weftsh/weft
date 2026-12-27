//! A throwaway Postgres for the tests of `weft-adapter-postgres`, and for the control plane's that count each call's
//! trips to the database: started only when one of those crates' tests run, on a free port, in a temporary directory, with durability off (it lives for one run), and stopped and
//! deleted when the run ends, red or green.

use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::Result;

/// The crate whose tests all need a database.
pub(crate) const CRATE: &str = "weft-adapter-postgres";
/// The crate with some that do.
pub(crate) const CONTROL_PLANE: &str = "weft-control-plane";
/// Those of the control plane's, by the module they are in, as nextest and libtest name them.
pub(crate) const TRIP_TESTS: &str = "database_trips_tests::";
/// Where those tests look for it.
pub(crate) const URL_VAR: &str = "WEFT_TEST_DATABASE_URL";

/// The library that counts what each statement reads, for the tests that hold a pass of a loop to it.
const COUNTS: &str = "pg_stat_statements";
/// How many statements it keeps, those of all databases of one run together: with fewer, one test's push out another's. What
/// makes a table is none of them (`track_utility`), or each database's migrations would be most of what it keeps.
const MOST_COUNTED: u32 = 100_000;

pub(crate) struct Throwaway {
    bin: PathBuf,
    dir: PathBuf,
    as_postgres: bool,
    pub(crate) url: String,
}

impl Throwaway {
    /// Starts one, or says why it cannot (no Postgres installed).
    pub(crate) fn start() -> Result<Self> {
        let bin =
            binaries().ok_or("no Postgres here: install it (initdb and pg_ctl), or set WEFT_POSTGRES_BIN")?;
        // Postgres refuses to run as root, so a root shell (a container, a sandbox) runs it as `postgres`.
        let as_postgres = is_root();
        let dir = std::env::temp_dir().join(format!("weft-postgres-{}", std::process::id()));
        if dir.exists() {
            std::fs::remove_dir_all(&dir)?;
        }
        std::fs::create_dir_all(&dir)?;
        if as_postgres {
            check(Command::new("chown").arg("postgres").arg(&dir), "chown")?;
        }
        let port = free_port()?;
        let this = Self { bin, dir, as_postgres, url: format!("postgres://weft@127.0.0.1:{port}/postgres") };
        let data = this.dir.join("data");
        let initdb = this.tool("initdb");
        this.run(
            &initdb,
            &[
                "-D".as_ref(),
                data.as_os_str(),
                "-U".as_ref(),
                "weft".as_ref(),
                "--auth=trust".as_ref(),
                "-E".as_ref(),
                "UTF8".as_ref(),
                "--no-sync".as_ref(),
                "--no-instructions".as_ref(),
            ],
        )?;
        let options = format!(
            "-p {port} -k {} -c listen_addresses=127.0.0.1 -c max_connections=300 -c fsync=off \
             -c synchronous_commit=off -c full_page_writes=off {}",
            this.dir.display(),
            counting()
        );
        let log = this.dir.join("log");
        let pg_ctl = this.tool("pg_ctl");
        this.run(
            &pg_ctl,
            &[
                "-D".as_ref(),
                data.as_os_str(),
                "-o".as_ref(),
                options.as_ref(),
                "-l".as_ref(),
                log.as_os_str(),
                "-w".as_ref(),
                "-s".as_ref(),
                "start".as_ref(),
            ],
        )
        .map_err(|e| {
            let said = std::fs::read_to_string(&log).unwrap_or_default();
            format!("{e}; the server's log is {}{}", log.display(), what_it_lacks(&said))
        })?;
        Ok(this)
    }

    fn tool(&self, name: &str) -> PathBuf {
        self.bin.join(name)
    }

    fn run(&self, program: &Path, args: &[&std::ffi::OsStr]) -> Result {
        let mut command = if self.as_postgres {
            let mut c = Command::new("runuser");
            c.args(["-u", "postgres", "--"]).arg(program);
            c
        } else {
            Command::new(program)
        };
        command.args(args).current_dir(&self.dir);
        check(&mut command, &program.display().to_string())
    }
}

impl Drop for Throwaway {
    fn drop(&mut self) {
        let data = self.dir.join("data");
        let pg_ctl = self.tool("pg_ctl");
        let stopped = self.run(
            &pg_ctl,
            &[
                "-D".as_ref(),
                data.as_os_str(),
                "-m".as_ref(),
                "immediate".as_ref(),
                "-s".as_ref(),
                "stop".as_ref(),
            ],
        );
        if let Err(error) = stopped {
            eprintln!("  could not stop the test Postgres: {error}");
        }
        if let Err(error) = std::fs::remove_dir_all(&self.dir) {
            eprintln!("  could not remove {}: {error}", self.dir.display());
        }
    }
}

/// The directory holding `initdb` and `pg_ctl`: `WEFT_POSTGRES_BIN`, then the newest Debian or Ubuntu
/// install (as on GitHub's runners), then whatever is on `PATH`.
fn binaries() -> Option<PathBuf> {
    if let Some(dir) = std::env::var_os("WEFT_POSTGRES_BIN") {
        return Some(PathBuf::from(dir));
    }
    let mut versions: Vec<(u32, PathBuf)> = std::fs::read_dir("/usr/lib/postgresql")
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| {
            let version = entry.file_name().to_str()?.parse().ok()?;
            let bin = entry.path().join("bin");
            bin.join("initdb").exists().then_some((version, bin))
        })
        .collect();
    versions.sort();
    if let Some((_, bin)) = versions.pop() {
        return Some(bin);
    }
    let found = Command::new("sh").args(["-c", "command -v initdb"]).output().ok()?;
    let path = String::from_utf8(found.stdout).ok()?;
    Path::new(path.trim()).parent().filter(|_| found.status.success()).map(Path::to_path_buf)
}

/// The options with which a server counts what the tests ask it. `with_database` in `tools/factory/gates.sh` has them too,
/// and so has what those tests say to somebody with a server of their own (`all_it_needs`).
fn counting() -> String {
    format!(
        "-c shared_preload_libraries={COUNTS} -c {COUNTS}.max={MOST_COUNTED} -c {COUNTS}.track_utility=off"
    )
}

/// What to install, where the `log` of a server that did not start says it has no `COUNTS`.
fn what_it_lacks(log: &str) -> &'static str {
    if log.contains(&format!("could not access file \"{COUNTS}\"")) {
        "; it has no pg_stat_statements: install the package that brings it, postgresql-<version> on Debian and Ubuntu, \
         postgresql-contrib elsewhere"
    } else {
        ""
    }
}

fn is_root() -> bool {
    Command::new("id").arg("-u").output().is_ok_and(|out| out.stdout.trim_ascii() == b"0")
}

/// A port nothing is listening on. Another process could take it before Postgres does; then the start
/// fails and says so, which is rare enough not to retry.
fn free_port() -> Result<u16> {
    Ok(TcpListener::bind("127.0.0.1:0")?.local_addr()?.port())
}

fn check(command: &mut Command, name: &str) -> Result {
    let output = command.output()?;
    if output.status.success() {
        return Ok(());
    }
    Err(format!(
        "{name} failed ({}): {}{}",
        output.status,
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    )
    .into())
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCRIPT: &str = include_str!("../../tools/factory/gates.sh");
    const TRIPS: &str =
        include_str!("../../bins/control-plane/src/http/database_trips_loops_history_tests.rs");
    /// The function whose sentence says how to start a server of one's own.
    const SENTENCE: &str = "fn all_it_needs() -> String {";

    /// A test run by hand gets its Postgres from the script. With another option there it stops for what the gates never
    /// meet: `this Postgres does not count what a statement reads`, or `Postgres threw counted statements away` (#1493).
    /// Whoever then starts one as that message says meets the same again, if it says another option (#1512).
    #[test]
    fn whoever_starts_one_by_hand_is_given_the_same_options_for_counting() {
        let counting = counting();
        let ours = for_counting(&counting);
        assert_eq!(ours.len(), 3, "{ours:?}");
        assert_eq!(for_counting(body(SCRIPT, "with_database() {")), ours);
        assert_eq!(for_counting(body(TRIPS, SENTENCE)), ours);
    }

    #[test]
    fn a_sentence_with_another_number_or_one_option_less_is_not_the_same() {
        let counting = counting();
        let ours = for_counting(&counting);
        let sentence = body(TRIPS, SENTENCE);
        let fewer = format!("{COUNTS}.max={}", MOST_COUNTED / 2);
        for option in &ours {
            for instead in ["", &fewer] {
                assert_ne!(for_counting(&sentence.replace(option, instead)), ours, "{option}");
            }
        }
    }

    #[test]
    #[should_panic(expected = "nothing begins with `fn all_it_needs() -> String {`")]
    fn a_file_without_the_sentence_is_refused() {
        body(&TRIPS.replace("all_it_needs", "what_it_needs"), SENTENCE);
    }

    /// What is in the function of `source` that begins with the line `opening`.
    fn body<'a>(source: &'a str, opening: &str) -> &'a str {
        let from = source.split_once(&format!("\n{opening}\n"));
        let (_, from) = from.unwrap_or_else(|| panic!("nothing begins with `{opening}`"));
        from.split_once("\n}").unwrap_or_else(|| panic!("`{opening}` does not end")).0
    }

    /// Each `name=value` of `options` that is about counting, in the order of their names.
    fn for_counting(options: &str) -> Vec<&str> {
        let words = options.split(|c: char| c.is_whitespace() || "\"(),".contains(c));
        let mut found: Vec<_> = words.filter(|word| word.contains(COUNTS)).collect();
        found.sort_unstable();
        found
    }

    #[test]
    fn a_server_without_the_library_that_counts_says_which_package_brings_it() {
        let log = "2026-12-27 09:40:12.345 UTC [4242] FATAL:  could not access file \"pg_stat_statements\": No such file \
                   or directory\n2026-12-27 09:40:12.345 UTC [4242] LOG:  database system is shut down\n";
        assert!(what_it_lacks(log).contains("postgresql-contrib"));
        assert_eq!(what_it_lacks("FATAL:  could not bind IPv4 address \"127.0.0.1\""), "");
    }
}
