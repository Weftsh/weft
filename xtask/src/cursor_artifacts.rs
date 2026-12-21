//! Static gate: committed source and tests must never hardcode `/opt/cursor/` paths (Cursor-only
//! directories fail with EACCES on GitHub Actions and other machines). Use `tmpdir`, `testInfo.outputPath`,
//! or `WEFT_SCREENSHOT_DIR` instead (decision 0214).

use std::path::Path;

const FORBIDDEN: &str = "/opt/cursor/";

/// Finds hardcoded `/opt/cursor/` paths in committed source and test files.
pub(crate) fn shape(root: &Path, files: &[String]) -> Vec<String> {
    let mut problems = Vec::new();
    for file in files.iter().filter(|f| scanned(f)) {
        let Ok(text) = std::fs::read_to_string(root.join(file)) else { continue };
        for (number, line) in text.lines().enumerate() {
            let code = line.split("//").next().unwrap_or(line);
            if code.contains(FORBIDDEN) {
                problems.push(format!(
                    "{file}:{}: hardcoded `{FORBIDDEN}` is forbidden (decision 0214): write screenshots \
                     under tmpdir / test output / WEFT_SCREENSHOT_DIR",
                    number + 1
                ));
            }
        }
    }
    problems
}

fn scanned(file: &str) -> bool {
    if file == "xtask/src/cursor_artifacts.rs" {
        return false;
    }
    let lower = file.to_ascii_lowercase();
    lower.ends_with(".rs")
        || lower.ends_with(".ts")
        || lower.ends_with(".tsx")
        || lower.ends_with(".js")
        || lower.ends_with(".mjs")
        || lower.ends_with(".cjs")
        || lower.ends_with(".feature")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn temp_dir(label: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "xtask-cursor-artifacts-{label}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).expect("clock").as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn shape_flags_hardcoded_opt_cursor_in_ts() {
        let root = temp_dir("hit");
        let path = root.join("web/dashboard/tests/steps/marketplace.ts");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, "const dir = \"/opt/cursor/artifacts\";\n").unwrap();
        let found = shape(&root, &["web/dashboard/tests/steps/marketplace.ts".into()]);
        assert_eq!(found.len(), 1, "{found:?}");
        assert!(found[0].contains("/opt/cursor/"), "{found:?}");
    }

    #[test]
    fn shape_allows_tmpdir_screenshots() {
        let root = temp_dir("ok");
        let path = root.join("web/dashboard/tests/steps/marketplace.ts");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, "const dir = join(tmpdir(), \"weft-dashboard-screenshots\");\n").unwrap();
        assert!(shape(&root, &["web/dashboard/tests/steps/marketplace.ts".into()]).is_empty());
    }
}
