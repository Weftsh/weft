//! Text for environment variable commands: list, pull, copy-from, and encrypted export.

use weft_contracts::{EnvList, EnvValues};
use weft_domain::dotenv_line;

use crate::Done;

pub(crate) fn said(done: &Done) -> String {
    match done {
        Done::EnvList(project, list) if list.variables.is_empty() => {
            format!("{project} has no variables yet. Set one with `weft env set {project} <NAME> <value>`.")
        }
        Done::EnvList(_, list) => env_table(list),
        Done::EnvChanged(project, changed) => crate::changes::env_changed(project, changed),
        Done::EnvValues(project, values) => dotenv(project, values),
        Done::EnvCopied(project, copied) => crate::changes::env_copied(project, copied),
        Done::EnvExported(project, exported) => crate::changes::env_exported(project, exported),
        _ => String::new(),
    }
}

fn env_table(list: &EnvList) -> String {
    let width = list.variables.iter().map(|v| v.name.len()).max().unwrap_or(0).max(4);
    let mut lines = vec![format!("{:width$}  ENVIRONMENTS", "NAME")];
    lines.extend(list.variables.iter().map(|v| format!("{:width$}  {}", v.name, v.environments.join(", "))));
    lines.join("\n")
}

/// A .env file: `NAME=value`, quoted only when a value needs it, so most lines read as they were set and a shell that
/// reads the file runs none of it.
pub(crate) fn dotenv(project: &str, values: &EnvValues) -> String {
    let mut lines = vec![format!("# weft env pull {project} --environment {}", values.environment)];
    lines.extend(values.values.iter().map(|(name, value)| dotenv_line(name, value)));
    lines.join("\n")
}
