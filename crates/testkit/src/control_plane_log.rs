//! The `ControlPlaneLog` contract: `weft_testkit::control_plane_log_contract!((log, guard))`. Its lines are of the
//! module `weft-contract` and dated 1970, so a real project's can be found and left out (decision 0125).

use std::path::{Path, PathBuf};

use weft_domain::Timestamp;
use weft_domain::log_line::{FieldValue, LeavingLine, Level, LogLine, Origin, Program};
use weft_ports::ControlPlaneLog;

/// A line that says `message`, as it leaves.
pub fn line(message: &str) -> LeavingLine {
    LogLine {
        at: Timestamp::from_millis(1_000),
        level: Level::Error,
        origin: Origin::control_plane("weft-contract", "0.0.0-contract"),
        request_id: Some("req_4x7k".to_owned()),
        message: message.to_owned(),
        fields: vec![("status".to_owned(), FieldValue::Whole(503))],
    }
    .leaving()
}

/// The crates of Weft's that write lines in `program`, itself and those its `Cargo.toml` in `folder` runs with, and that
/// are not on its list: a server's lines of theirs would be refused.
pub fn crates_not_listed(program: Program, folder: &Path) -> Vec<String> {
    let listed = program.crates_of_servers();
    crates_run_by(folder)
        .into_iter()
        .filter(|(name, folder)| !listed.contains(&name.as_str()) && writes_lines(&folder.join("src")))
        .map(|(name, _)| name)
        .collect()
}

/// The modules of the crates on `program`'s list, tests aside, that [`Origin::of_server`] refuses: a server's lines of
/// theirs would be missing, and nothing would say so. `folder` holds the program's `Cargo.toml`.
pub fn modules_refused(program: Program, folder: &Path) -> Vec<String> {
    let crates = crates_run_by(folder);
    let modules = program.crates_of_servers().iter().flat_map(|listed| {
        let (name, folder) = crates
            .iter()
            .find(|(name, _)| name == listed)
            .unwrap_or_else(|| panic!("{listed} is on the list of {program:?}, which does not run with it"));
        modules_of(name, &folder.join("src"))
    });
    modules.filter(|module| Origin::of_server(program, module, "0.0.0").is_none()).collect()
}

/// The crates of Weft's that the program in `folder` runs with, itself first, as Rust names them, and where each is.
fn crates_run_by(folder: &Path) -> Vec<(String, PathBuf)> {
    let manifest = |folder: &Path| std::fs::read_to_string(folder.join("Cargo.toml")).unwrap();
    let root = folder.ancestors().skip(1).find(|above| above.join("Cargo.toml").exists()).unwrap();
    let (own, workspace) = (manifest(folder), manifest(root));
    let named = |name: &str| name.replace('-', "_");
    let mut section = "";
    let mut crates = vec![(named(own.split('"').nth(1).unwrap()), folder.to_owned())];
    for line in own.lines() {
        if line.starts_with('[') {
            section = before(line, &["#"]);
        }
        let runs = section.ends_with("dependencies]") && !section.contains("dev-");
        let Some(name) = line.split(['.', ' ']).next().filter(|name| runs && name.starts_with("weft-"))
        else {
            continue;
        };
        let path = workspace.lines().find_map(|line| line.strip_prefix(name)?.split("path = \"").nth(1));
        let path = path.and_then(|path| path.split('"').next()).unwrap_or_else(|| panic!("where is {name}?"));
        crates.push((named(name), root.join(path)));
    }
    crates
}

/// What stands in `line` before a comment, which begins with one of `marks`.
fn before<'a>(line: &'a str, marks: &[&str]) -> &'a str {
    marks.iter().fold(line, |line, mark| line.split(mark).next().unwrap_or(line)).trim_end()
}

/// Every module of the crate `name`, whose code is in `src`, as `tracing` names it in a line.
fn modules_of(name: &str, src: &Path) -> Vec<String> {
    let roots = ["lib.rs", "main.rs"].map(|root| src.join(root));
    let mut modules = vec![name.to_owned()];
    for root in roots.iter().filter(|root| root.exists()) {
        modules_below(name, root, src, &mut modules);
    }
    modules.sort();
    modules.dedup();
    modules
}

/// Adds the modules that `file`, itself the module `of`, declares, and those below them. Theirs are in the folder
/// `beside`, unless a `#[path]` says where. What is in a file `_tests.rs` is left out: no program has it.
fn modules_below(of: &str, file: &Path, beside: &Path, modules: &mut Vec<String>) {
    let text = std::fs::read_to_string(file).unwrap_or_else(|error| panic!("{}: {error}", file.display()));
    // The modules written out in this file that the line is in, by how far it stands in: the code is formatted.
    let mut inside: Vec<&str> = Vec::new();
    let mut path = None;
    for line in text.lines() {
        let code = line.trim_start();
        if code.starts_with("#[") {
            path = code.strip_prefix("#[path = \"").and_then(|path| path.split('"').next()).or(path);
            continue;
        }
        let path = path.take();
        let code = before(code, &["//", "/*"]);
        let declared = if code.starts_with("pub") { code.split_once("mod ") } else { None };
        let Some(rest) = code.strip_prefix("mod ").or(declared.map(|(_, rest)| rest)) else { continue };
        let Some(name) = rest.strip_suffix(';').or(rest.strip_suffix(" {")) else { continue };
        inside.truncate((line.len() - line.trim_start().len()) / 4);
        let module = [&[of], inside.as_slice(), &[name]].concat().join("::");
        if rest.ends_with('{') {
            inside.push(name);
            modules.push(module);
            continue;
        }
        let folder = inside.iter().fold(beside.to_owned(), |folder, name| folder.join(name));
        // A file that a `#[path]` names has its own modules beside it, as `mod.rs` has.
        let (file, beside) = match path {
            Some(path) => {
                let file = file.with_file_name(path);
                (file.clone(), file.with_file_name(""))
            }
            None if folder.join(name).join("mod.rs").exists() => {
                (folder.join(name).join("mod.rs"), folder.join(name))
            }
            None => (folder.join(format!("{name}.rs")), folder.join(name)),
        };
        if !file.to_string_lossy().ends_with("_tests.rs") {
            modules_below(&module, &file, &beside, modules);
            modules.push(module);
        }
    }
}

/// Whether any file in `folder` or below it names `tracing::`.
fn writes_lines(folder: &Path) -> bool {
    std::fs::read_dir(folder).unwrap().map(|entry| entry.unwrap().path()).any(|path| {
        if path.is_dir() {
            return writes_lines(&path);
        }
        path.extension().is_some_and(|kind| kind == "rs")
            && std::fs::read_to_string(&path).unwrap().contains("tracing::")
    })
}

pub async fn takes_a_batch_of_lines(log: &impl ControlPlaneLog) {
    log.send(vec![line("the first line"), line("the second line")]).await.unwrap();
}

pub async fn takes_a_batch_without_lines(log: &impl ControlPlaneLog) {
    log.send(Vec::new()).await.unwrap();
}

#[macro_export]
macro_rules! control_plane_log_contract {
    (async $make:expr, $run:path) => {
        mod control_plane_log_contract {
            #[allow(unused_imports)]
            use super::*;
            $crate::__contract_cases!(control_plane_log; async $make, $run; takes_a_batch_of_lines, takes_a_batch_without_lines);
        }
    };
    ($make:expr) => {
        mod control_plane_log_contract {
            #[allow(unused_imports)]
            use super::*;
            $crate::__contract_cases!(control_plane_log; sync $make; takes_a_batch_of_lines, takes_a_batch_without_lines);
        }
    };
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::TempDir;

    #[test]
    fn a_crate_that_writes_lines_and_is_not_on_the_list_is_named() {
        let root = TempDir::new("crates-not-listed");
        let write = |path: &str, text: &str| {
            let path = root.path().join(path);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        };
        let paths =
            ["new", "quiet", "test"].map(|name| format!("weft-{name} = {{ path = \"crates/{name}\" }}\n"));
        write("Cargo.toml", &format!("[workspace.dependencies]\n{}", paths.concat()));
        let manifest = "[package]\nname = \"weft-agent\"\n\n[dependencies] # why\ntracing.workspace = true\n\
                        weft-new = { workspace = true }\nweft-quiet.workspace = true\n\n\
                        [dev-dependencies] # why\nweft-test.workspace = true\n";
        write("bins/agent/Cargo.toml", manifest);
        write("bins/agent/src/lib.rs", "tracing::info!(\"up\");");
        write("crates/new/src/deep/er.rs", "use tracing::warn;");
        write("crates/quiet/src/lib.rs", "// says nothing");
        write("crates/test/src/lib.rs", "tracing::info!(\"of a test\");");
        let not_listed = |program| crates_not_listed(program, &root.path().join("bins/agent"));
        assert_eq!(not_listed(Program::Agent), ["weft_new"]);
        assert_eq!(not_listed(Program::Router), ["weft_agent", "weft_new"]);
    }

    #[test]
    fn a_module_of_a_listed_crate_whose_lines_would_be_refused_is_named() {
        let root = TempDir::new("modules-refused");
        let write = |path: &str, text: &str| {
            let path = root.path().join(path);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        };
        write("Cargo.toml", "[workspace]\n");
        write("bins/router/Cargo.toml", "[package]\nname = \"weft-router\"\n");
        let long = "a_module_with_a_name_that_runs_on_and_on";
        let lib = format!(
            "mod disk_test_x; // why\npub(crate) mod tls; /* why */\npub mod parsers {{ // why\n    \
             pub mod {long} {{\n    }}\n}}\n\
             #[cfg(test)]\n#[path = \"lib_tests.rs\"]\nmod {long}_tests;\n"
        );
        write("bins/router/src/lib.rs", &lib);
        write("bins/router/src/main.rs", "mod only_main;\n");
        write("bins/router/src/only_main.rs", "");
        write("bins/router/src/disk_test_x.rs", "");
        write("bins/router/src/tls.rs", "#[path = \"tls_keep.rs\"]\nmod keep;\nmod below;\n");
        write("bins/router/src/tls_keep.rs", "mod task_test_y;\n");
        write("bins/router/src/task_test_y.rs", "");
        write("bins/router/src/tls/below.rs", "");
        let folder = root.path().join("bins/router");
        let all = modules_of("weft_router", &folder.join("src"));
        let refused = [
            "weft_router::disk_test_x".to_owned(),
            format!("weft_router::parsers::{long}"),
            "weft_router::tls::keep::task_test_y".to_owned(),
        ];
        assert_eq!(modules_refused(Program::Router, &folder), refused);
        let passed: Vec<_> = all.iter().filter(|module| !refused.contains(module)).collect();
        let names = ["", "::only_main", "::parsers", "::tls", "::tls::below", "::tls::keep"];
        assert_eq!(passed, names.map(|name| format!("weft_router{name}")).iter().collect::<Vec<_>>());
    }
}
