//! Static gate: production code must never bare-kill pasta (or pasta.avx2) out from under live containers.
//! That was the v0.1.8 outage: `pkill -x pasta` severed port forwarding and left apps unreachable (decision 0207).

use std::path::Path;

use crate::scan::strip_comments_preserving_newlines;
use crate::security::without_tests;

#[path = "orphan_kills_shells.rs"]
mod shells;

/// Finds bare pasta process kills in non-test production sources, and the kills in scripts that end their own shell.
pub(crate) fn shape(root: &Path, files: &[String]) -> Vec<String> {
    let mut problems = shells::shape(root, files);
    for file in files.iter().filter(|f| scanned(f)) {
        let Ok(text) = std::fs::read_to_string(root.join(file)) else { continue };
        if !kills_by_name(&text) {
            continue;
        }
        let code = without_tests(&strip_comments_preserving_newlines(&text));
        for (number, line) in code.lines().enumerate() {
            if pasta_process_kill(file, line) {
                problems.push(format!(
                    "{file}:{}: bare kill of pasta under live containers is forbidden (decision 0207): restart \
                     each affected container through the runtime instead of `pkill`/`killall` pasta",
                    number + 1
                ));
            }
        }
    }
    problems
}

fn scanned(file: &str) -> bool {
    file.ends_with(".rs")
        && !file.ends_with("_tests.rs")
        && !file.contains("/tests/")
        && file != "xtask/src/orphan_kills.rs"
        && (file.starts_with("bins/") || file.starts_with("crates/") || file.starts_with("xtask/"))
}

fn kills_by_name(text: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    lower.contains("pkill") || lower.contains("killall")
}

/// A production line that kills pasta by name. In `weft-adapter-runc` any `pkill`/`killall` is refused: that is
/// where the v0.1.8 `end_running_pastas` lived. Elsewhere, the kill and `pasta` must appear on the same line.
fn pasta_process_kill(file: &str, line: &str) -> bool {
    if !kills_by_name(line) {
        return false;
    }
    let lower = line.to_ascii_lowercase();
    if file.contains("adapters/runc") {
        return true;
    }
    lower.contains("pasta") || line.contains("PASTAS")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scan::{Strings, at_the_edges};
    use std::path::PathBuf;

    fn temp_dir(label: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "xtask-orphan-kills-{label}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).expect("clock").as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn catches_pkill_pasta_and_any_pkill_in_runc() {
        assert!(pasta_process_kill(
            "crates/adapters/runc/src/network_upgrade.rs",
            r#"Command::new("pkill").args(["-x", name])"#
        ));
        assert!(pasta_process_kill("bins/agent/src/x.rs", r#"Command::new("pkill").args(["-x", "pasta"])"#));
        assert!(pasta_process_kill("bins/agent/src/x.rs", "killall pasta.avx2"));
        assert!(!pasta_process_kill("crates/application/src/uninstall.rs", r#"pkill -KILL -u weft"#));
        assert!(!pasta_process_kill("crates/adapters/runc/src/network.rs", "pasta --version"));
        assert!(!pasta_process_kill("crates/adapters/runc/src/network.rs", "network::disconnect(&bundle)"));
    }

    #[test]
    fn shape_flags_a_bare_pkill_in_runc_production_source() {
        let root = temp_dir("flag");
        let file = "crates/adapters/runc/src/bad_kill.rs";
        let path = root.join(file);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(
            &path,
            "fn end() {\n    let _ = \"https://weft.sh\"; Command::new(\"pkill\").args([\"-x\", \"pasta\"]);\n}\n",
        )
        .unwrap();
        let found = shape(&root, &[file.to_owned()]);
        assert_eq!(found.len(), 1, "{found:?}");
        assert!(found[0].contains("decision 0207"), "{found:?}");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn finds_a_kill_below_a_test_function_but_none_inside_a_test_item() {
        let root = temp_dir("below");
        let file = "bins/agent/src/caller_ports.rs";
        std::fs::create_dir_all(root.join("bins/agent/src")).unwrap();
        let kill = r#"Command::new("pkill").args(["-x", "pasta"]);"#;
        let text = format!(
            "#[cfg(test)]\nfn early() {{\n    {kill}\n}}\n\nfn late() {{\n    {kill}\n}}\n\n#[cfg(test)]\n\
             mod tests {{\n    {kill}\n}}\n"
        );
        std::fs::write(root.join(file), text).unwrap();
        let found = shape(&root, &[file.to_owned()]);
        let _ = std::fs::remove_dir_all(&root);
        assert_eq!(found.len(), 1, "{found:?}");
        assert!(found[0].starts_with(&format!("{file}:7: ")), "{found:?}");
    }

    /// Comments are out before the lines are read, so a line that still starts with `//` is one of a string.
    #[test]
    fn finds_a_kill_on_a_line_of_a_string_that_looks_like_a_comment() {
        let root = temp_dir("slashes");
        let file = "bins/agent/src/caller_ports.rs";
        std::fs::create_dir_all(root.join("bins/agent/src")).unwrap();
        let text = "// pkill -x pasta\nconst END: &str = r#\"\n//usr/bin/pkill -x pasta\n\"#;\n";
        std::fs::write(root.join(file), text).unwrap();
        let found = shape(&root, &[file.to_owned()]);
        let _ = std::fs::remove_dir_all(&root);
        assert_eq!(found.len(), 1, "{found:?}");
        assert!(found[0].starts_with(&format!("{file}:3: ")), "{found:?}");
    }

    #[test]
    fn is_asked_the_hard_cases() {
        let root = temp_dir("edges");
        let file = "bins/agent/src/x.rs";
        std::fs::create_dir_all(root.join("bins/agent/src")).unwrap();
        let strings =
            Strings::Read("the `pkill` it looks for is in one: a program's name, or an install script");
        at_the_edges(r#"Command::new("pkill").args(["-x", "pasta"]);"#, strings, |text| {
            std::fs::write(root.join(file), text).unwrap();
            !shape(&root, &[file.to_owned()]).is_empty()
        });
        let _ = std::fs::remove_dir_all(&root);
    }
}
