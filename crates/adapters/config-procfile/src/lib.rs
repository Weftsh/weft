//! A Procfile, read as Heroku reads it: one `type: command` per line.
//!
//! `web` receives HTTP traffic, `release` runs before a revision takes traffic (a failure aborts the
//! release), a type starting with `cron` whose command starts with five cron fields is a cron job, as Piku reads it
//! (`cron-nightly: 0 3 * * * node nightly.js`, decision 0095), and every other type is a background worker.

use std::collections::BTreeSet;

use weft_domain::{ConfigKind, DeploySpec, ProcessError};
use weft_ports::{ConfigError, ConfigSource, RepoFiles};

const FILE: &str = "Procfile";

#[derive(Debug, Clone, Copy, Default)]
pub struct Procfile;

impl ConfigSource for Procfile {
    fn kind(&self) -> ConfigKind {
        ConfigKind::Procfile
    }

    fn load(&self, files: &dyn RepoFiles) -> Result<Option<DeploySpec>, ConfigError> {
        let Some(bytes) = files.read(FILE) else { return Ok(None) };
        let text = String::from_utf8(bytes).map_err(|_| invalid(0, "is not UTF-8 text"))?;
        let mut spec = DeploySpec::empty(ConfigKind::Procfile);
        // A cron job is not a service, so the domain cannot see a second one of the same name: this can.
        let mut named = BTreeSet::new();
        for (index, line) in text.lines().enumerate() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let (name, command) = parse_line(index + 1, line)?;
            let again = if named.insert(name) { Ok(()) } else { Err(ProcessError::Again) };
            again.and_then(|()| spec.add_process(name, command)).map_err(|error| {
                let problem = match error {
                    ProcessError::Name => {
                        "has a process type that is not letters, digits, `_` or `-`".to_owned()
                    }
                    ProcessError::NoCommand => format!("gives `{name}` no command"),
                    ProcessError::Again => format!("defines `{name}` a second time"),
                    ProcessError::Schedule(why) => {
                        format!("gives `{name}` a schedule Weft cannot read: {why}")
                    }
                };
                invalid(index + 1, &problem)
            })?;
        }
        Ok(Some(spec))
    }
}

/// Splits a line at its first colon; the domain's process rules judge the two halves.
fn parse_line(number: usize, line: &str) -> Result<(&str, &str), ConfigError> {
    let (name, command) = line.split_once(':').ok_or_else(|| invalid(number, "is not `type: command`"))?;
    Ok((name.trim(), command.trim()))
}

fn invalid(line: usize, problem: &str) -> ConfigError {
    let at = if line == 0 { String::new() } else { format!("line {line} ") };
    ConfigError::Invalid { file: FILE.to_owned(), message: format!("{at}{problem}") }
}

#[cfg(test)]
mod tests {
    use weft_adapter_fakes::MemoryFiles;
    use weft_domain::{Service, ServiceKind};

    use super::*;

    weft_testkit::config_source_contract!(Procfile, &[("Procfile", "web: node server.js")], "Procfile");

    fn service(name: &str, command: &str, kind: ServiceKind) -> Service {
        Service { name: name.to_owned(), command: command.to_owned(), kind }
    }

    fn load(text: &str) -> Result<Option<DeploySpec>, ConfigError> {
        Procfile.load(&MemoryFiles::new(&[("Procfile", text)]))
    }

    #[test]
    fn reads_web_worker_and_release_processes() {
        let spec =
            load("# processes\nweb: npm start\nworker: node jobs.js\n\nrelease: npx prisma migrate deploy\n")
                .unwrap()
                .unwrap();
        assert_eq!(
            spec.services,
            [
                service("web", "npm start", ServiceKind::Web),
                service("worker", "node jobs.js", ServiceKind::Worker)
            ]
        );
        assert_eq!(spec.build.release_command.as_deref(), Some("npx prisma migrate deploy"));
    }

    #[test]
    fn reads_a_cron_process_as_a_schedule_and_a_command() {
        let spec = load("web: npm start\ncron-digest: 0 8 * * * node digest.js\ncron: node clock.js\n")
            .unwrap()
            .unwrap();
        assert_eq!(spec.crons, [weft_domain::Cron::command("node digest.js", "0 8 * * *")]);
        let names: Vec<&str> = spec.services.iter().map(|s| s.name.as_str()).collect();
        assert_eq!(names, ["web", "cron"], "a cron process with no schedule is a worker");
    }

    #[test]
    fn keeps_colons_inside_the_command() {
        let spec = load("web: gunicorn app:server --bind 0.0.0.0:$PORT").unwrap().unwrap();
        assert_eq!(spec.services[0].command, "gunicorn app:server --bind 0.0.0.0:$PORT");
    }

    #[test]
    fn says_which_line_is_wrong() {
        let message = |text: &str| match load(text) {
            Err(ConfigError::Invalid { message, .. }) => message,
            other => panic!("{text:?} gave {other:?}"),
        };
        assert_eq!(message("web npm start"), "line 1 is not `type: command`");
        assert_eq!(message("web: a\nweb: b"), "line 2 defines `web` a second time");
        assert_eq!(message("cron: 0 3 * * * a\ncron: 0 4 * * * b"), "line 2 defines `cron` a second time");
        assert!(
            message("web: a\ncron-x: 0 3 * * MON b")
                .starts_with("line 2 gives `cron-x` a schedule Weft cannot read")
        );
        assert_eq!(message("cron: 0 3 * * *"), "line 1 gives `cron` no command");
        assert_eq!(message("\nworker:"), "line 2 gives `worker` no command");
        assert_eq!(message("my web: x"), "line 1 has a process type that is not letters, digits, `_` or `-`");
    }
}
