use super::{as_encoded, as_typed, shape};
use crate::scan::in_every_layout;
use crate::test_programs::program;
use std::io::{BufRead, BufReader};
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
fn refuses_a_urls_pathname_as_the_path_of_a_file() {
    for line in [
        // As `tools/walk/stack.mjs` had it: nothing in it names what the program was started by.
        "export const HERE = path.dirname(new URL(import.meta.url).pathname);",
        ENCODED,
        "if (fs.realpathSync(process.argv[1]) === new URL(import.meta.url).pathname) {",
        "const page = readFileSync(new URL(\"./page (1).html\", import.meta.url).pathname);",
        "const at = new URL(import.meta.url)\n  .pathname;",
    ] {
        assert_eq!(
            as_encoded(&format!("const asked = new URL(request.url).pathname;\n{line}\n")),
            [2],
            "{line}"
        );
    }
}

#[test]
fn passes_a_file_read_by_its_url_and_the_path_of_an_address() {
    for line in [
        "export const HERE = import.meta.dirname;",
        "const at = fileURLToPath(new URL(\"../page.html\", import.meta.url));",
        "const page = readFileSync(new URL(\"./page.html\", import.meta.url)); const at = new URL(request.url).pathname;",
        "// new URL(import.meta.url).pathname",
    ] {
        assert_eq!(as_encoded(&format!("{line}\n")), Vec::<usize>::new(), "{line}");
    }
}

#[test]
fn sees_a_programs_own_path_in_every_layout() {
    let passed_over = [
        ("by a name", "a side or a URL put in a constant first is not seen, as the top of the check says"),
        ("type arguments", "`URL` and `fileURLToPath` take none"),
        (
            "behind // in a page",
            "`strip_ts_comments` leaves a page's text out of account, and a page asks for no path of its own file",
        ),
    ];
    let own = "import.meta.url";
    in_every_layout("new URL(import.meta.url).pathname", own, &passed_over, |text| {
        !as_encoded(text).is_empty()
    });
    let guard = "if (process.argv[1] === fileURLToPath(import.meta.url)) main();";
    in_every_layout(guard, own, &passed_over, |text| !as_typed(text).is_empty());
}

#[test]
fn names_the_file_and_the_line_and_passes_this_tree() {
    let dir = std::env::temp_dir().join(format!("xtask-started-by-path-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("a.mjs"),
        format!("\n{DECODED}\n{ENCODED}\nconst at = new URL(import.meta.url).pathname;\n"),
    )
    .unwrap();
    let found = shape(&dir, &["a.mjs".to_owned()]);
    std::fs::remove_dir_all(&dir).unwrap();
    // A line with both mistakes is named once: what to write instead mends both.
    let begins = ["a.mjs:2: compares", "a.mjs:3: compares", "a.mjs:4: takes"];
    assert!(
        found.len() == 3 && found.iter().zip(begins).all(|(one, begin)| one.starts_with(begin)),
        "{found:?}"
    );

    let root = crate::own_tree::whole();
    assert_eq!(shape(root, &crate::scan::repo_files(root).unwrap()), Vec::<String>::new());
}

/// The site's server has no tests of its own beside it, as the walk's two programs do.
#[cfg(unix)]
#[test]
fn the_sites_server_serves_through_a_link_and_not_when_imported() {
    let serve = "web/site/tests/serve.mjs";
    let own = crate::own_tree::file(serve);
    let link = std::env::temp_dir().join(format!("xtask-started-through-{}", std::process::id()));
    let _ = std::fs::remove_file(&link);
    // The link is to all of the repository, and of that only the server is run.
    std::os::unix::fs::symlink(crate::own_tree::whole(), &link).unwrap();

    let mut started =
        program("node").arg(link.join(serve)).env("PORT", "0").stdout(Stdio::piped()).spawn().unwrap();
    let mut said = String::new();
    // One that does nothing ends, and its output with it.
    BufReader::new(started.stdout.take().unwrap()).read_line(&mut said).unwrap();
    let _ = started.kill();
    started.wait().unwrap();
    std::fs::remove_file(&link).unwrap();
    assert!(said.starts_with("serving dist on "), "{said:?}");

    let import = format!("import({:?}).then((it) => console.log(typeof it.serve))", own);
    for args in [&[][..], &["/nonexist"]] {
        let ran = program("node").args(["-e", &import]).args(args).output().unwrap();
        assert_eq!(String::from_utf8_lossy(&ran.stdout), "function\n", "{args:?}: {ran:?}");
    }
}
