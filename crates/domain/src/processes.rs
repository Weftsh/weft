//! A project's processes, by the Procfile's rules, whichever file names them (a Procfile, or `processes` in
//! platform.json, decision 0061): `web` receives HTTP traffic, `release` runs before a revision takes traffic and
//! a failure stops the release, and every other name is a background worker.

use crate::deploy_spec::{DeploySpec, Service, ServiceKind};

/// Why a process cannot be added.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ProcessError {
    #[error("is not a name of letters, digits, `_` or `-`")]
    Name,
    #[error("has no command")]
    NoCommand,
    #[error("is named a second time")]
    Again,
}

/// Whether `name` may name a process: letters, digits, `_` or `-`, as Heroku's process types are.
pub fn is_process_name(name: &str) -> bool {
    !name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

impl DeploySpec {
    /// Adds the process `name` running `command` (trimmed): the release command for `release`, the web service
    /// for `web`, a worker for any other name. Each name once.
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
}
