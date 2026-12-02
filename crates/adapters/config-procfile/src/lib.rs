//! A Procfile, read as Heroku reads it: one `type: command` per line.
//!
//! `web` receives HTTP traffic, `release` runs before a revision takes traffic (a failure aborts the
//! release), and every other type is a background worker.

use weft_domain::{ConfigKind, DeploySpec, Service, ServiceKind};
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
        for (index, line) in text.lines().enumerate() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let (name, command) = parse_line(index + 1, line)?;
            if spec.services.iter().any(|s| s.name == name)
                || (name == "release" && spec.build.release_command.is_some())
            {
                return Err(invalid(index + 1, &format!("defines `{name}` a second time")));
            }
            match name {
                "release" => spec.build.release_command = Some(command.to_owned()),
                "web" => spec.services.push(service(name, command, ServiceKind::Web)),
                _ => spec.services.push(service(name, command, ServiceKind::Worker)),
            }
        }
        Ok(Some(spec))
    }
}

fn parse_line(number: usize, line: &str) -> Result<(&str, &str), ConfigError> {
    let (name, command) = line.split_once(':').ok_or_else(|| invalid(number, "is not `type: command`"))?;
    let (name, command) = (name.trim(), command.trim());
    if name.is_empty() || !name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-') {
        return Err(invalid(number, "has a process type that is not letters, digits, `_` or `-`"));
    }
    if command.is_empty() {
        return Err(invalid(number, &format!("gives `{name}` no command")));
    }
    Ok((name, command))
}

fn service(name: &str, command: &str, kind: ServiceKind) -> Service {
    Service { name: name.to_owned(), command: command.to_owned(), kind }
}

fn invalid(line: usize, problem: &str) -> ConfigError {
    let at = if line == 0 { String::new() } else { format!("line {line} ") };
    ConfigError::Invalid { file: FILE.to_owned(), message: format!("{at}{problem}") }
}

#[cfg(test)]
mod tests {
    use weft_adapter_fakes::MemoryFiles;

    use super::*;

    weft_testkit::config_source_contract!(Procfile, &[("Procfile", "web: node server.js")], "Procfile");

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
        assert_eq!(message("\nworker:"), "line 2 gives `worker` no command");
        assert_eq!(message("my web: x"), "line 1 has a process type that is not letters, digits, `_` or `-`");
    }
}
