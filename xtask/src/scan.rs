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

pub(crate) use rust::{
    blank_literals, literals_of, split_rust_statements, strip_comments_preserving_newlines,
};
pub(crate) use text::{
    strip_all_ts_comments, strip_hash_comments, strip_sql_comments, strip_toml_comments, strip_ts_comments,
};

/// The Unslop bar: a file has one job, and past this many lines it has more than one.
pub(crate) const MAX_LINES: usize = 400;
const SIZED_EXTENSIONS: [&str; 6] = ["rs", "ts", "tsx", "tla", "astro", "mjs"];
/// What the web lint (Unslop) sizes under `web/`.
const WEB_LINT_EXTENSIONS: [&str; 8] = ["ts", "tsx", "mts", "cts", "js", "jsx", "mjs", "cjs"];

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
        .filter_map(|file| {
            let extension = Path::new(file).extension()?.to_str()?;
            let web_lint = file.starts_with("web/") && WEB_LINT_EXTENSIONS.contains(&extension);
            if !web_lint && !SIZED_EXTENSIONS.contains(&extension) {
                return None;
            }
            let text = std::fs::read_to_string(root.join(file)).ok()?;
            // The web lint counts what is after the last newline too. The merger runs only this check on a pull request
            // joined with main, so a web file this one passes must pass there.
            let (lines, counted) = if web_lint {
                (text.split('\n').count(), " as the web lint counts them, with what follows the last newline")
            } else {
                (text.lines().count(), "")
            };
            (lines > MAX_LINES).then(|| {
                format!(
                    "{file} has {lines} lines{counted} (limit {MAX_LINES}): split it by responsibility before adding to it"
                )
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
#[path = "scan_edges_scripts.rs"]
mod edges_scripts;
#[cfg(test)]
pub(crate) use edges_scripts::in_every_layout;

#[cfg(test)]
mod tests {
    use super::{forbidden_code, oversized_files};

    /// What `oversized_files` says of each file, written with that many lines and a newline after the last.
    fn said_of(name: &str, sizes: &[(&str, usize)]) -> Vec<String> {
        let dir = std::env::temp_dir().join(format!("weft-xtask-scan-{name}-{}", std::process::id()));
        for (file, lines) in sizes {
            let path = dir.join(file);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, "a;\n".repeat(*lines)).unwrap();
        }
        let files: Vec<String> = sizes.iter().map(|(file, _)| (*file).to_owned()).collect();
        let found = oversized_files(&dir, &files);
        std::fs::remove_dir_all(&dir).unwrap();
        found
    }

    /// #1053 and #1154 joined: 400 lines and the newline that ends the last, which the web lint calls 401.
    #[test]
    fn counts_a_web_file_as_the_web_lint_does() {
        for extension in ["ts", "tsx", "mts", "cts", "js", "jsx", "mjs", "cjs"] {
            let [under, at, over] =
                ["under", "at", "over"].map(|name| format!("web/dashboard/src/{name}.{extension}"));
            let found = said_of("web-sizes", &[(&under, 399), (&at, 400), (&over, 401)]);
            assert_eq!(found.len(), 2, "{extension}: {found:?}");
            let counted = "lines as the web lint counts them, with what follows the last newline (limit 400)";
            assert!(found[0].starts_with(&format!("{at} has 401 {counted}")), "{}", found[0]);
            assert!(found[1].starts_with(&format!("{over} has 402 {counted}")), "{}", found[1]);
        }
    }

    #[test]
    fn counts_a_file_the_web_lint_does_not_read_by_its_lines() {
        let at = ["crates/domain/src/at.rs", "tools/e2e/at.mjs", "web/site/src/pages/at.astro"];
        assert_eq!(said_of("sizes-at", &at.map(|file| (file, 400))), Vec::<String>::new());
        let found = said_of("sizes-over", &at.map(|file| (file, 401)));
        assert_eq!(found.len(), 3, "{found:?}");
        for (said, file) in found.iter().zip(at) {
            assert!(said.starts_with(&format!("{file} has 401 lines (limit 400)")), "{said}");
        }
        // Never sized outside web/, however long.
        assert_eq!(
            said_of("sizes-other", &[("crates/contracts/src/mcp_apps/over.js", 401)]),
            Vec::<String>::new()
        );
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
