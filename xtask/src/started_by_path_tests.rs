use super::{as_typed, shape};
use crate::test_programs::program;
use std::io::{BufRead, BufReader};
use std::path::Path;
use std::process::Stdio;

/// As `tools/walk/compare.mjs` and `tools/walk/calls.mjs` had it.
const ENCODED: &str = "if (process.argv[1] === new URL(import.meta.url).pathname) {";
/// As `web/site/tests/serve.mjs` had it.
const DECODED: &str = "if (process.argv[1] === fileURLToPath(import.meta.url)) {";
const MENDED: &str = "if (fs.existsSync(process.argv[1] ?? \"\") && fs.realpathSync(process.argv[1]) === fileURLToPath(import.meta.url)) {";

#[test]
fn refuses_the_path_as_typed_beside_the_programs_own() {
    for guard in [
        ENCODED,
        DECODED,
        "if (fileURLToPath(import.meta.url) == process.argv[1]) {",
        "if (process.argv[1] !== import.meta.filename) process.exit();",
        "if (process.argv[1] && process.argv[1] === fileURLToPath(import.meta.url)) {",
        "if (import.meta.url === pathToFileURL(process.argv[1]).href) {",
        "if (import.meta.url === `file://${process.argv[1]}`) {",
        "const started = path.resolve(process.argv[1]) === fileURLToPath(import.meta.url);",
        "if (\n  process.argv[1] ===\n  fileURLToPath(import.meta.url)\n) {",
        "if (fs.realpathSync(process.argv[1]) === new URL(import.meta.url).pathname) {",
    ] {
        let line = 2 + guard.split("==").next().unwrap().matches('\n').count();
        assert_eq!(as_typed(&format!("const at = \"https://weft.sh\";\n{guard}\n")), [line], "{guard}");
    }
}

#[test]
fn passes_a_path_without_links_and_a_comparison_of_something_else() {
    for guard in [
        MENDED,
        "if (import.meta.main) {",
        // web/dashboard/tests/again.mjs: a link on the way leaves the file's name as it is.
        "if (process.argv[1] && basename(process.argv[1]) === \"again.mjs\") {",
        "const [mine, by] = [path.basename(process.argv[1]), `${this.data}/walked-by`];",
        "if (process.argv[1] === undefined && other === import.meta.url) {",
        &format!("// {ENCODED}"),
    ] {
        assert_eq!(as_typed(&format!("{guard}\n")), Vec::<usize>::new(), "{guard}");
    }
}

#[test]
fn names_the_file_and_the_line_and_passes_this_tree() {
    let dir = std::env::temp_dir().join(format!("xtask-started-by-path-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("a.mjs"), format!("\n{DECODED}\n")).unwrap();
    let found = shape(&dir, &["a.mjs".to_owned()]);
    std::fs::remove_dir_all(&dir).unwrap();
    assert!(matches!(found.as_slice(), [one] if one.starts_with("a.mjs:2: ")), "{found:?}");

    let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    assert_eq!(shape(root, &crate::scan::repo_files(root).unwrap()), Vec::<String>::new());
}

/// The site's server has no tests of its own beside it, as the walk's two programs do.
#[cfg(unix)]
#[test]
fn the_sites_server_serves_through_a_link_and_not_when_imported() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    let link = std::env::temp_dir().join(format!("xtask-started-through-{}", std::process::id()));
    let _ = std::fs::remove_file(&link);
    std::os::unix::fs::symlink(root, &link).unwrap();
    let serve = "web/site/tests/serve.mjs";

    let mut started =
        program("node").arg(link.join(serve)).env("PORT", "0").stdout(Stdio::piped()).spawn().unwrap();
    let mut said = String::new();
    // One that does nothing ends, and its output with it.
    BufReader::new(started.stdout.take().unwrap()).read_line(&mut said).unwrap();
    let _ = started.kill();
    started.wait().unwrap();
    std::fs::remove_file(&link).unwrap();
    assert!(said.starts_with("serving dist on "), "{said:?}");

    let import = format!("import({:?}).then((it) => console.log(typeof it.serve))", root.join(serve));
    for args in [&[][..], &["/nonexist"]] {
        let ran = program("node").args(["-e", &import]).args(args).output().unwrap();
        assert_eq!(String::from_utf8_lossy(&ran.stdout), "function\n", "{args:?}: {ran:?}");
    }
}
