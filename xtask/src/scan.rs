//! Checks that read files without compiling: file sizes, and what a pure layer may not call.
//! Also re-exports the one reader a language that static gates take comments out with (the rule pack's
//! `comment-cut-by-hand` refuses another).

use std::path::Path;
use std::process::Command;

use crate::Result;
use crate::security::without_tests;

#[path = "scan_rust.rs"]
mod rust;
#[path = "scan_text.rs"]
mod text;

pub(crate) use rust::{blank_literals, split_rust_statements, strip_comments_preserving_newlines};
pub(crate) use text::{strip_hash_comments, strip_sql_comments, strip_toml_comments, strip_ts_comments};

/// The Unslop bar: a file has one job, and past this many lines it has more than one.
pub(crate) const MAX_LINES: usize = 400;
const SIZED_EXTENSIONS: [&str; 6] = ["rs", "ts", "tsx", "tla", "astro", "mjs"];

/// Every file git would commit: tracked, plus new files that are not ignored. Asked for with `-z`, as git otherwise
/// quotes a name with an accent in it, and no check could open what it names.
pub(crate) fn repo_files(root: &Path) -> Result<Vec<String>> {
    let output = Command::new("git")
        .args(["ls-files", "-z", "--cached", "--others", "--exclude-standard"])
        .current_dir(root)
        .output()?;
    if !output.status.success() {
        return Err(format!("git ls-files failed: {}", String::from_utf8_lossy(&output.stderr)).into());
    }
    Ok(String::from_utf8(output.stdout)?.split_terminator('\0').map(str::to_owned).collect())
}

pub(crate) fn oversized_files(root: &Path, files: &[String]) -> Vec<String> {
    files
        .iter()
        .filter(|file| {
            Path::new(file).extension().and_then(|ext| ext.to_str()).is_some_and(|ext| SIZED_EXTENSIONS.contains(&ext))
        })
        .filter_map(|file| {
            let text = std::fs::read_to_string(root.join(file)).ok()?;
            // The web lint (Unslop) counts what is after the last newline too. The merger runs only this check on a pull
            // request joined with main, so a web file this one passes must pass there.
            let lines = if file.starts_with("web/") { text.split('\n').count() } else { text.lines().count() };
            (lines > MAX_LINES).then(|| {
                format!("{file} has {lines} lines (limit {MAX_LINES}): split it by responsibility before adding to it")
            })
        })
        .collect()
}

/// Calls a pure layer may not make, in its non-test code: what of each file ships (`without_tests`),
/// skipping `*_tests.rs` files and comments.
pub(crate) fn forbidden_code(root: &Path, files: &[String], rules: &[(&str, &[String])]) -> Vec<String> {
    let mut found = Vec::new();
    for (dir, forbidden) in rules {
        let prefix = format!("{dir}/src/");
        for file in
            files.iter().filter(|f| f.starts_with(&prefix) && f.ends_with(".rs") && !f.ends_with("_tests.rs"))
        {
            let Ok(text) = std::fs::read_to_string(root.join(file)) else { continue };
            // Most files name none of them, and reading comments out of every one is most of what this check takes.
            if !forbidden.iter().any(|call| text.contains(call.as_str())) {
                continue;
            }
            let code = without_tests(&strip_comments_preserving_newlines(&text));
            for (number, line) in code.lines().enumerate() {
                if let Some(call) = forbidden.iter().find(|f| line.contains(f.as_str())) {
                    found.push(format!(
                        "{file}:{}: `{call}` in a pure layer: take it as a port (Clock, a store, a runner) and implement it in an adapter",
                        number + 1
                    ));
                }
            }
        }
    }
    found
}

#[cfg(test)]
#[path = "scan_edges.rs"]
mod edges;
#[cfg(test)]
pub(crate) use edges::{Strings, at_the_edges, misled};

#[cfg(test)]
mod tests {
    use super::{forbidden_code, oversized_files};

    /// #1053 and #1154 joined: 400 lines and the newline that ends the last, which the web lint calls 401.
    #[test]
    fn counts_a_web_file_as_the_web_lint_does() {
        let dir = std::env::temp_dir().join(format!("weft-xtask-scan-sizes-{}", std::process::id()));
        let files = ["web/dashboard/src/at.ts", "web/dashboard/src/under.ts", "crates/domain/src/at.rs"];
        for (file, lines) in files.iter().zip([400, 399, 400]) {
            let path = dir.join(file);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, "a;\n".repeat(lines)).unwrap();
        }
        let found = oversized_files(&dir, &files.map(str::to_owned));
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(found.len(), 1, "{found:?}");
        assert!(found[0].starts_with("web/dashboard/src/at.ts has 401 lines (limit 400)"), "{}", found[0]);
    }

    #[test]
    fn finds_io_in_a_pure_layers_code_but_not_in_its_tests_or_comments() {
        let dir = std::env::temp_dir().join(format!("weft-xtask-scan-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("crates/domain/src")).unwrap();
        let code = "fn a() {}\n// std::fs is fine in a comment\nfn b() { let _ = (\"https://weft.sh\", std::fs::read(\"x\")); }\n#[cfg(test)]\nmod t { fn c() { std::fs::read(\"y\"); } }\n";
        std::fs::write(dir.join("crates/domain/src/lib.rs"), code).unwrap();
        std::fs::write(dir.join("crates/domain/src/x_tests.rs"), "std::fs::read(\"z\");").unwrap();
        let files = ["crates/domain/src/lib.rs".to_owned(), "crates/domain/src/x_tests.rs".to_owned()];
        let forbidden = ["std::fs".to_owned()];
        let found = forbidden_code(&dir, &files, &[("crates/domain", &forbidden)]);
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(found.len(), 1, "{found:?}");
        assert!(found[0].starts_with("crates/domain/src/lib.rs:3: `std::fs`"), "{}", found[0]);
    }

    #[test]
    fn finds_a_clock_below_a_test_method_but_none_inside_a_test_item() {
        let dir = std::env::temp_dir().join(format!("weft-xtask-scan-below-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("crates/application/src")).unwrap();
        let file = "crates/application/src/clouds.rs".to_owned();
        let code = "impl A {\n    #[cfg(test)]\n    fn early(&self) {\n        Instant::now();\n    }\n\n    \
                    fn late(&self) {\n        Instant::now();\n    }\n}\n#[cfg(test)]\nmod tests {\n    \
                    fn b() {\n        Instant::now();\n    }\n}\n";
        std::fs::write(dir.join(&file), code).unwrap();
        let forbidden = ["Instant::now".to_owned()];
        let found = forbidden_code(&dir, &[file], &[("crates/application", &forbidden)]);
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(found.len(), 1, "{found:?}");
        assert!(found[0].starts_with("crates/application/src/clouds.rs:8: `Instant::now`"), "{}", found[0]);
    }

    /// Comments are out before the lines are read, so a line that still starts with `//` is one of a string.
    #[test]
    fn finds_a_clock_after_a_string_whose_last_line_looks_like_a_comment() {
        let dir = std::env::temp_dir().join(format!("weft-xtask-scan-slashes-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("crates/application/src")).unwrap();
        let file = "crates/application/src/clouds.rs".to_owned();
        let code = "// Instant::now\nfn a() {\n    b(\n        \"one\n// two\", Instant::now());\n}\n";
        std::fs::write(dir.join(&file), code).unwrap();
        let forbidden = ["Instant::now".to_owned()];
        let found = forbidden_code(&dir, &[file], &[("crates/application", &forbidden)]);
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(found.len(), 1, "{found:?}");
        assert!(found[0].starts_with("crates/application/src/clouds.rs:5: `Instant::now`"), "{}", found[0]);
    }
}
