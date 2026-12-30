//! The commands the runtime service leaves for root to run: `weft-ssh-keys-only` (decision 2034), `weft-ssh-guard`
//! (decision 2042) and the install's own `weft-uninstall`, kept as this release has it (decision 0063).

use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};

use weft_application::{UNINSTALL, UNINSTALL_FILE};
use weft_domain::ssh::{guard, keys_only};

/// Root's own copy of this program, never the agent's: the `weft` user can change that one.
const PROGRAM: &str = "/usr/local/lib/weft/runtime/current/weft-agent";

/// A command, the first word it gives [`PROGRAM`], and what is said of it in its file.
type Command = (&'static str, &'static str, &'static str);

const COMMANDS: [Command; 2] = [
    (
        keys_only::COMMAND_FILE,
        "ssh-keys-only",
        "# Turns SSH passwords off on this server, or on again, where root says so (decision 2034). Weft's runtime service\n\
         # writes this file.\n",
    ),
    (
        guard::COMMAND_FILE,
        "ssh-guard",
        "# Turns the block on SSH guessing on or off on this server, where root says so (decision 2042). Weft's runtime\n\
         # service writes this file.\n",
    ),
];

/// Leaves the commands where root finds them, on servers installed before there were any too: the runtime service calls
/// this as it starts. Nothing is written where there is no copy of root's for them to run, as on a developer's machine.
pub(crate) fn leave_commands() {
    leave_commands_under(Path::new("/"));
}

fn leave_commands_under(root: &Path) {
    let commands = COMMANDS.map(|command| (command.0, text_of(command)));
    for (path, text) in commands.into_iter().chain([(UNINSTALL_FILE, UNINSTALL.to_owned())]) {
        match leave_command_under(root, path, &text) {
            Ok(false) => {}
            Ok(true) => tracing::info!(path, "wrote a command for root to run"),
            Err(error) => tracing::warn!(%error, path, "cannot write a command for root to run"),
        }
    }
}

fn text_of((_, word, about): Command) -> String {
    format!(
        "#!/bin/sh\n\
         {about}\
         PATH=/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin\n\
         export PATH\n\
         exec {PROGRAM} {word} \"$@\"\n"
    )
}

/// Whether it had to be written.
fn leave_command_under(root: &Path, file: &str, command: &str) -> std::io::Result<bool> {
    let at = |file: &str| root.join(file.trim_start_matches('/'));
    let file = at(file);
    let there = std::fs::metadata(&file).is_ok_and(|is| is.permissions().mode() & 0o777 == 0o755)
        && std::fs::read_to_string(&file).is_ok_and(|text| text == command);
    if there || !at(PROGRAM).is_file() {
        return Ok(false);
    }
    put(&file, command, 0o755).map(|()| true)
}

/// Writes `file` whole, or not at all. Each time under a new name first: of two at once under one name, the first to end
/// would put in place what the other has only begun to write (`specs/tla/SshGuardChoice.tla`).
pub(crate) fn put(file: &Path, text: &str, mode: u32) -> std::io::Result<()> {
    static WRITTEN: AtomicU64 = AtomicU64::new(0);
    let folder = file.parent().unwrap_or(Path::new("/"));
    std::fs::create_dir_all(folder)?;
    let (name, nth) =
        (file.file_name().unwrap_or_default().display(), WRITTEN.fetch_add(1, Ordering::Relaxed));
    let new = folder.join(format!(".{name}.{}-{nth}.new", std::process::id()));
    std::fs::write(&new, text)
        .and_then(|()| std::fs::set_permissions(&new, std::fs::Permissions::from_mode(mode)))
        .and_then(|()| std::fs::rename(&new, file))
        .inspect_err(|_| {
            let _ = std::fs::remove_file(&new);
        })
}

#[cfg(test)]
mod tests {
    use weft_testkit::TempDir;

    use super::*;

    #[test]
    fn each_command_is_written_where_it_is_missing_or_differs_and_runs_roots_own_copy() {
        for (command, name) in COMMANDS.into_iter().zip(["ssh-keys-only", "ssh-guard"]) {
            let dir = TempDir::new("ssh-commands");
            let file = dir.path().join(format!("usr/local/bin/weft-{name}"));
            let write = || leave_command_under(dir.path(), command.0, &text_of(command)).unwrap();
            assert!(!write() && !file.exists(), "there is no program of root's for it to run");
            let program = dir.path().join("usr/local/lib/weft/runtime/current/weft-agent");
            std::fs::create_dir_all(program.parent().unwrap()).unwrap();
            std::fs::write(&program, "").unwrap();
            assert!(write());
            let text = std::fs::read_to_string(&file).unwrap();
            let runs = format!("\nexec /usr/local/lib/weft/runtime/current/weft-agent {name} \"$@\"\n");
            assert!(text.starts_with("#!/bin/sh\n# Turns ") && text.ends_with(&runs), "{text}");
            assert!(!text.contains("/var/lib/weft"), "{text}");
            assert!(!write(), "it is there");
            std::fs::write(&file, "an older one").unwrap();
            assert!(write());
            std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o644)).unwrap();
            assert!(write());
            assert_eq!(std::fs::read_to_string(&file).unwrap(), text);
            assert_eq!(std::fs::metadata(&file).unwrap().permissions().mode() & 0o777, 0o755);
        }
    }

    /// The uninstall as the install script writes it, between its marks.
    fn installed_uninstall() -> String {
        let server = weft_domain::ServerId::parse("srv_1").unwrap();
        let settings = weft_application::InstallSettings {
            server: &server,
            control_plane: "https://cp.example.com",
            agent_token: "a-token-of-at-least-thirty-two-chars",
            releases: "https://github.com/weftsh/weft/releases/download",
            version: "0.1.0",
            release_key: None,
            locked_down: false,
        };
        let script = weft_application::install_script(&settings).unwrap();
        let (_, rest) =
            script.split_once("\ncat > /usr/local/bin/weft-uninstall <<'WEFT_UNINSTALL'\n").unwrap();
        rest.split_once("WEFT_UNINSTALL\n").unwrap().0.to_owned()
    }

    /// The script there was the install's alone, so one written before a file of the service's left that file behind
    /// (#2296).
    #[test]
    fn an_older_uninstall_is_replaced_by_the_installs_own_which_takes_away_all_the_service_leaves() {
        let dir = TempDir::new("older-uninstall");
        let (root, bin) = (dir.path().join("server"), dir.path().join("bin"));
        let file = root.join("usr/local/bin/weft-uninstall");
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(&file, "#!/bin/sh\n# an older one\n").unwrap();
        leave_commands_under(&root);
        let older = std::fs::read_to_string(&file).unwrap();
        assert_eq!(older, "#!/bin/sh\n# an older one\n", "there is no program of root's");

        let program = root.join(PROGRAM.trim_start_matches('/'));
        std::fs::create_dir_all(program.parent().unwrap()).unwrap();
        std::fs::write(&program, "").unwrap();
        let units = root.join("etc/systemd/system");
        crate::nofile_limit::reconcile_at(&units, true);
        put(&root.join("etc/weft/ssh-guard"), "on\n", 0o644).unwrap();
        leave_commands_under(&root);
        let now = std::fs::read_to_string(&file).unwrap();
        assert!(now == installed_uninstall(), "not what the install writes:\n{now}");
        assert_eq!(std::fs::metadata(&file).unwrap().permissions().mode() & 0o777, 0o755);
        let commands = COMMANDS.map(|(file, ..)| root.join(file.trim_start_matches('/')));
        assert!(commands.iter().all(|command| command.is_file()));
        assert_eq!(std::fs::read_dir(&units).unwrap().count(), 3, "a drop-in for each unit");

        // With no other program to find, it reaches nothing of the machine the test runs on.
        std::fs::create_dir_all(&bin).unwrap();
        weft_testkit::write_program(&bin.join("id"), "#!/bin/sh\n[ \"$1\" = -u ] && echo 0\n");
        for real in ["grep", "rm", "rmdir"] {
            let at = ["/bin", "/usr/bin"].map(|folder| Path::new(folder).join(real));
            let at = at.iter().find(|at| at.exists()).unwrap();
            std::os::unix::fs::symlink(at, bin.join(real)).unwrap();
        }
        let mut uninstall = std::process::Command::new("/bin/sh");
        uninstall.arg(&file).env_clear().env("PATH", &bin).env("WEFT_UNINSTALL_ROOT", &root);
        let ran = uninstall.output().unwrap();
        assert!(ran.status.success(), "{}", String::from_utf8_lossy(&ran.stderr));
        let left = |folder: &str| std::fs::read_dir(root.join(folder)).map_or(0, Iterator::count);
        assert_eq!(["usr/local/bin", "etc/weft", "etc/systemd/system"].map(left), [0, 0, 0]);
    }

    /// Two of root's commands, or one and the service, write the same file.
    #[test]
    fn a_file_written_by_several_at_once_is_whole_all_the_while_and_none_of_them_fails() {
        let dir = TempDir::new("put-at-once");
        let file = dir.path().join("ssh-guard");
        put(&file, "on\n", 0o644).unwrap();
        std::thread::scope(|threads| {
            for text in ["on\n", "off\n", "on\n", "off\n"] {
                threads.spawn(|| (0..500).for_each(|_| put(&file, text, 0o644).unwrap()));
            }
            for _ in 0..2000 {
                let text = std::fs::read_to_string(&file).unwrap();
                assert!(["on\n", "off\n"].contains(&text.as_str()), "{text:?}");
            }
        });
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1, "nothing else is left there");
    }
}
