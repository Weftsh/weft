//! The file `weft-ssh-keys-only`, which the runtime service leaves for root to run (decision 2034).

use std::os::unix::fs::PermissionsExt;
use std::path::Path;

use weft_domain::ssh::keys_only::COMMAND_FILE;

/// Root's own copy of this program, never the agent's: the `weft` user can change that one.
const PROGRAM: &str = "/usr/local/lib/weft/runtime/current/weft-agent";

/// Leaves the command where root finds it, on servers installed before there was one too: the runtime service calls this
/// as it starts. Nothing is written where there is no copy of root's for it to run, as on a developer's machine.
pub(crate) fn leave_command() {
    match leave_command_under(Path::new("/")) {
        Ok(false) => {}
        Ok(true) => tracing::info!(path = COMMAND_FILE, "wrote the command that turns SSH passwords off"),
        Err(error) => {
            tracing::warn!(%error, path = COMMAND_FILE, "cannot write the command that turns SSH passwords off");
        }
    }
}

/// Whether it had to be written.
fn leave_command_under(root: &Path) -> std::io::Result<bool> {
    let at = |file: &str| root.join(file.trim_start_matches('/'));
    let command = format!(
        "#!/bin/sh\n\
         # Turns SSH passwords off on this server, or on again, where root says so (decision 2034). Weft's runtime service\n\
         # writes this file.\n\
         PATH=/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin\n\
         export PATH\n\
         exec {PROGRAM} ssh-keys-only \"$@\"\n"
    );
    let file = at(COMMAND_FILE);
    let there = std::fs::metadata(&file).is_ok_and(|is| is.permissions().mode() & 0o777 == 0o755)
        && std::fs::read_to_string(&file).is_ok_and(|text| text == command);
    if there || !at(PROGRAM).is_file() {
        return Ok(false);
    }
    put(&file, &command, 0o755).map(|()| true)
}

/// Writes `file` whole, or not at all.
pub(crate) fn put(file: &Path, text: &str, mode: u32) -> std::io::Result<()> {
    let folder = file.parent().unwrap_or(Path::new("/"));
    std::fs::create_dir_all(folder)?;
    let new = folder.join(format!(".{}.new", file.file_name().unwrap_or_default().display()));
    std::fs::write(&new, text)?;
    std::fs::set_permissions(&new, std::fs::Permissions::from_mode(mode))?;
    std::fs::rename(&new, file)
}

#[cfg(test)]
mod tests {
    use weft_testkit::TempDir;

    use super::*;

    #[test]
    fn the_command_is_written_where_it_is_missing_or_differs_and_runs_roots_own_copy() {
        let dir = TempDir::new("ssh-keys-only-command");
        let file = dir.path().join("usr/local/bin/weft-ssh-keys-only");
        let write = || leave_command_under(dir.path()).unwrap();
        assert!(!write() && !file.exists(), "there is no program of root's for it to run");
        let program = dir.path().join("usr/local/lib/weft/runtime/current/weft-agent");
        std::fs::create_dir_all(program.parent().unwrap()).unwrap();
        std::fs::write(&program, "").unwrap();
        assert!(write());
        let text = std::fs::read_to_string(&file).unwrap();
        assert!(
            text.contains("\nexec /usr/local/lib/weft/runtime/current/weft-agent ssh-keys-only \"$@\"\n"),
            "{text}"
        );
        assert!(!write(), "it is there");
        std::fs::write(&file, "an older one").unwrap();
        assert!(write());
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o644)).unwrap();
        assert!(write());
        assert_eq!(std::fs::read_to_string(&file).unwrap(), text);
        assert_eq!(std::fs::metadata(&file).unwrap().permissions().mode() & 0o777, 0o755);
    }
}
