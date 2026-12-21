//! Static gate: committed source must never hardcode `/opt/cursor/` paths.
//! Those exist only on Cursor cloud VMs; on GitHub Actions and ordinary developer machines
//! `mkdirSync("/opt/cursor/...")` fails with `EACCES` and breaks Playwright gates (PR #81).

use std::path::Path;

/// Split so this module's non-test code does not match itself.
const FORBIDDEN: &str = concat!("/opt/", "cursor/");

/// Extensions (and workflow names) the gate reads.
fn scanned(file: &str) -> bool {
    if file == "xtask/src/cursor_paths.rs" {
        return false;
    }
    let lower = file.to_ascii_lowercase();
    lower.ends_with(".rs")
        || lower.ends_with(".ts")
        || lower.ends_with(".tsx")
        || lower.ends_with(".mjs")
        || lower.ends_with(".js")
        || lower.ends_with(".yml")
        || lower.ends_with(".yaml")
        || lower.ends_with(".feature")
        || lower.ends_with(".sh")
        || lower.ends_with(".astro")
}

/// Finds hardcoded Cursor VM artifact paths in committed source, tests, and workflows.
pub(crate) fn shape(root: &Path, files: &[String]) -> Vec<String> {
    let mut problems = Vec::new();
    for file in files.iter().filter(|f| scanned(f)) {
        let Ok(text) = std::fs::read_to_string(root.join(file)) else {
            continue;
        };
        for (number, line) in text.lines().enumerate() {
            if line.contains(FORBIDDEN) {
                problems.push(format!(
                    "{file}:{}: hardcoded `{FORBIDDEN}` path: Cursor VM artifact dirs fail with EACCES on \
                     GitHub Actions and local machines; write under `os.tmpdir()`, `testInfo.outputPath(...)`, \
                     or a repo-local path (optionally overridden by an env var)",
                    number + 1
                ));
            }
        }
    }
    problems
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_dir(label: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "xtask-cursor-paths-{label}-{}-{}",
            std::process::id(),
            SystemTime::now().duration_since(UNIX_EPOCH).expect("clock").as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn rejects_opt_cursor_literal() {
        let root = temp_dir("reject");
        let file = "web/dashboard/tests/steps/bad.ts";
        let path = root.join(file);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        // Built with concat! so this test source itself does not trip the gate when scanned in-repo.
        let bad = format!("const dir = \"{}artifacts\";\n", concat!("/opt/", "cursor/"));
        std::fs::write(&path, bad).unwrap();
        let found = shape(&root, &[file.to_owned()]);
        assert_eq!(found.len(), 1, "{found:?}");
        assert!(found[0].contains("EACCES"), "{found:?}");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn allows_tmpdir_and_env_override() {
        let root = temp_dir("allow");
        let file = "web/dashboard/tests/steps/ok.ts";
        let path = root.join(file);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(
            &path,
            "import { tmpdir } from \"node:os\";\n\
             import { join } from \"node:path\";\n\
             const dir = process.env.WEFT_ARTIFACTS_DIR ?? join(tmpdir(), \"weft-artifacts\");\n",
        )
        .unwrap();
        let found = shape(&root, &[file.to_owned()]);
        assert!(found.is_empty(), "{found:?}");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn skips_own_module() {
        assert!(!scanned("xtask/src/cursor_paths.rs"));
        assert!(scanned("web/dashboard/tests/steps/settings.ts"));
        assert!(scanned(".github/workflows/ci.yml"));
    }
}
