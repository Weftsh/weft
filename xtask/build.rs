//! Finds every check in `src/security`, for `src/security.rs` to run: a check is a file there whose `shape` answers its
//! problems. Nothing lists them. A list can lack one, which then passes everything in silence, and two branches that
//! each add a check would both have to change it.

use std::error::Error;
use std::fmt::Write as _;
use std::path::Path;

/// What a check may ask for, by the name its `shape` gives it, and how it is handed over.
const GIVEN: [(&str, &str); 4] =
    [("root", "root"), ("files", "files"), ("code", "&code"), ("tests", "tests")];

fn main() -> Result<(), Box<dyn Error>> {
    println!("cargo::rerun-if-changed=src/security");
    let here = std::env::var("CARGO_MANIFEST_DIR")?;
    // The files written below are named by their whole path: `src/other_tree.rs` asks whose they are.
    println!("cargo::rustc-env=WEFT_XTASK_CHECKS_OF={here}");
    let folder = Path::new(&here).join("src/security");
    let mut files = std::fs::read_dir(&folder)?
        .map(|entry| Ok(entry?.path()))
        .collect::<Result<Vec<_>, std::io::Error>>()?;
    files.sort();
    let texts = files.iter().map(std::fs::read_to_string).collect::<Result<Vec<_>, _>>()?;
    let (mut modules, mut calls) = (String::new(), String::new());
    for (file, text) in files.iter().zip(&texts) {
        let name = file.file_name().and_then(|name| name.to_str()).ok_or("a file's name is not text")?;
        let check = name.strip_suffix(".rs").ok_or_else(|| format!("{name} is no check"))?;
        let Some((_, shape)) = text.split_once("\npub(super) fn shape(") else {
            // Part of a check, or its tests: one of the others says so, or nothing would ever run it.
            let named = format!("#[path = \"{name}\"]");
            if !texts.iter().any(|text| text.contains(&named)) {
                return Err(format!(
                    "src/security/{name} has no `pub(super) fn shape(` and no check names it"
                )
                .into());
            }
            continue;
        };
        let asked = shape.split(')').next().unwrap_or_default();
        let given = asked.split(',').map(str::trim).filter(|asked| !asked.is_empty()).map(|asked| {
            let name = asked.split(':').next().unwrap_or_default();
            GIVEN.iter().find(|(known, _)| *known == name).map(|(_, given)| *given).ok_or_else(|| {
                format!(
                    "src/security/{check}.rs asks for `{name}`: a check is given root, files, code or tests"
                )
            })
        });
        let given = given.collect::<Result<Vec<_>, _>>()?.join(", ");
        writeln!(modules, "#[path = {file:?}]\nmod {check};")?;
        writeln!(calls, "    problems.extend({check}::shape({given}));")?;
    }
    // Every file is read once, for all the checks that read code.
    let code = if calls.contains("&code") { "    let code = code(root, files);\n" } else { "" };
    let checks = format!(
        "{modules}\npub(crate) fn shape(root: &Path, files: &[String], tests: &TestFiles) -> Vec<String> {{\n{code}    \
         let mut problems = Vec::new();\n{calls}    problems\n}}\n"
    );
    Ok(std::fs::write(Path::new(&std::env::var("OUT_DIR")?).join("checks.rs"), checks)?)
}
