//! A project's processes, by the Procfile's rules, whichever file names them (a Procfile, or `processes` in
//! platform.json, decision 0061): `web` receives HTTP traffic, `release` runs before a revision takes traffic and
//! a failure stops the release, and every other name is a background worker, but a cron job: a name that starts with
//! `cron` and a command that starts with five cron fields, as Piku reads a Procfile (decision 0095).

use crate::cron::CronSchedule;
use crate::deploy_spec::{Cron, DeploySpec, Service, ServiceKind};

/// Why a process cannot be added.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ProcessError {
    #[error("is not a name of letters, digits, `_` or `-`")]
    Name,
    #[error("has no command")]
    NoCommand,
    #[error("is named a second time")]
    Again,
    /// A cron process whose schedule cannot be read: why.
    #[error("has a schedule Weft cannot read: {0}")]
    Schedule(String),
}

/// Whether `name` may name a process: letters, digits, `_` or `-`, as Heroku's process types are.
pub fn is_process_name(name: &str) -> bool {
    !name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

impl DeploySpec {
    /// Adds the process `name` running `command` (trimmed): the release command for `release`, the web service
    /// for `web`, a cron job for a `cron` name whose command starts with its schedule (`as_cron`), a worker for any
    /// other name. Each name once.
    pub fn add_process(&mut self, name: &str, command: &str) -> Result<(), ProcessError> {
        let command = command.trim();
        if !is_process_name(name) {
            return Err(ProcessError::Name);
        }
        if command.is_empty() {
            return Err(ProcessError::NoCommand);
        }
        let named = self.services.iter().any(|s| s.name == name)
            || (name == "release" && self.build.release_command.is_some());
        if named {
            return Err(ProcessError::Again);
        }
        if let Some((schedule, command)) = as_cron(name, command)? {
            self.crons.push(Cron::command(command, schedule.to_string()));
            return Ok(());
        }
        let kind = match name {
            "release" => {
                self.build.release_command = Some(command.to_owned());
                return Ok(());
            }
            "web" => ServiceKind::Web,
            _ => ServiceKind::Worker,
        };
        self.services.push(Service { name: name.to_owned(), command: command.to_owned(), kind });
        Ok(())
    }
}

/// A process whose name starts with `cron` and whose command starts with five cron fields is a cron job: its
/// schedule, and the rest of its command. `None` for every other process, a `cron` one whose command's first word is
/// anything but digits, `*`, `/`, `,` and `-` included (a clock process named `cron` stays a worker).
fn as_cron<'a>(name: &str, command: &'a str) -> Result<Option<(CronSchedule, &'a str)>, ProcessError> {
    let schedule_like = |word: &str| word.chars().all(|c| c.is_ascii_digit() || "*/,-".contains(c));
    if !name.starts_with("cron") || !command.split_whitespace().next().is_some_and(schedule_like) {
        return Ok(None);
    }
    let mut fields = Vec::new();
    let mut rest = command;
    for _ in 0..5 {
        let (field, after) =
            rest.trim_start().split_once(char::is_whitespace).unwrap_or((rest.trim_start(), ""));
        fields.push(field);
        rest = after;
    }
    let schedule =
        CronSchedule::parse(&fields.join(" ")).map_err(|error| ProcessError::Schedule(error.to_string()))?;
    match rest.trim() {
        "" => Err(ProcessError::NoCommand),
        command => Ok(Some((schedule, command))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::deploy_spec::ConfigKind;

    fn spec() -> DeploySpec {
        DeploySpec::empty(ConfigKind::Platform)
    }

    #[test]
    fn web_takes_traffic_release_runs_first_and_every_other_name_is_a_worker() {
        let mut spec = spec();
        spec.add_process("web", " npm start ").unwrap();
        spec.add_process("release", "npx prisma migrate deploy").unwrap();
        spec.add_process("emails-2", "node mail.js").unwrap();
        assert_eq!(spec.build.release_command.as_deref(), Some("npx prisma migrate deploy"));
        let services: Vec<_> =
            spec.services.iter().map(|s| (s.name.as_str(), s.command.as_str(), s.kind)).collect();
        assert_eq!(
            services,
            [("web", "npm start", ServiceKind::Web), ("emails-2", "node mail.js", ServiceKind::Worker)]
        );
    }

    #[test]
    fn refuses_a_name_a_procfile_would_refuse_an_empty_command_and_a_name_twice() {
        let mut spec = spec();
        for name in ["", "my web", "web:", "wörker", "$(x)"] {
            assert_eq!(spec.add_process(name, "x"), Err(ProcessError::Name), "{name:?}");
        }
        assert_eq!(spec.add_process("worker", "  "), Err(ProcessError::NoCommand));
        spec.add_process("release", "a").unwrap();
        assert_eq!(spec.add_process("release", "b"), Err(ProcessError::Again));
        spec.add_process("web", "a").unwrap();
        assert_eq!(spec.add_process("web", "b"), Err(ProcessError::Again));
        assert!(spec.services.len() == 1 && spec.build.release_command.as_deref() == Some("a"));
    }

    #[test]
    fn a_cron_name_whose_command_starts_with_a_schedule_is_a_cron_job() {
        let mut spec = spec();
        spec.add_process("cron-digest", "0  8 * * 1-5   node digest.js --since '1 day'").unwrap();
        spec.add_process("cron2", "*/15 * * * * echo tick").unwrap();
        assert_eq!(
            spec.crons,
            [
                Cron::command("node digest.js --since '1 day'", "0 8 * * 1-5"),
                Cron::command("echo tick", "*/15 * * * *")
            ]
        );
        assert!(spec.services.is_empty(), "{:?}", spec.services);
    }

    #[test]
    fn a_cron_name_whose_command_starts_with_no_schedule_is_a_worker_and_a_schedule_elsewhere_is_a_command() {
        let mut spec = spec();
        spec.add_process("cron", "node clock.js").unwrap();
        spec.add_process("nightly", "0 3 * * * node nightly.js").unwrap();
        let workers: Vec<_> = spec.services.iter().map(|s| (s.name.as_str(), s.command.as_str())).collect();
        assert_eq!(workers, [("cron", "node clock.js"), ("nightly", "0 3 * * * node nightly.js")]);
        assert!(spec.crons.is_empty());
    }

    #[test]
    fn refuses_a_cron_schedule_vercel_would_refuse_or_one_with_no_command_after_it() {
        let mut spec = spec();
        let refused = spec.add_process("cron", "0 8 * * MON node digest.js").unwrap_err();
        assert!(matches!(&refused, ProcessError::Schedule(why) if why.contains("0 8 * * MON")), "{refused}");
        assert!(matches!(spec.add_process("cron", "0 8 * *"), Err(ProcessError::Schedule(_))));
        assert_eq!(spec.add_process("cron", "0 8 * * *"), Err(ProcessError::NoCommand));
        assert!(matches!(spec.add_process("cron", "61 * * * * x"), Err(ProcessError::Schedule(_))));
        assert!(spec.crons.is_empty() && spec.services.is_empty());
    }
}
