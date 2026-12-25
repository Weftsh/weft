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
    let manifest = |folder: &Path| std::fs::read_to_string(folder.join("Cargo.toml")).unwrap();
    let root = folder.ancestors().skip(1).find(|above| above.join("Cargo.toml").exists()).unwrap();
    let (own, workspace) = (manifest(folder), manifest(root));
    let mut section = "";
    let mut crates = vec![(own.split('"').nth(1).unwrap(), folder.to_owned())];
    for line in own.lines() {
        if line.starts_with('[') {
            section = line;
        }
        let runs = section.ends_with("dependencies]") && !section.contains("dev-");
        let Some(name) = line.split(['.', ' ']).next().filter(|name| runs && name.starts_with("weft-"))
        else {
            continue;
        };
        let path = workspace.lines().find_map(|line| line.strip_prefix(name)?.split("path = \"").nth(1));
        let path = path.and_then(|path| path.split('"').next()).unwrap_or_else(|| panic!("where is {name}?"));
        crates.push((name, root.join(path)));
    }
    let writes =
        |(name, folder): (&str, PathBuf)| writes_lines(&folder.join("src")).then(|| name.replace('-', "_"));
    let listed = program.crates_of_servers();
    crates.into_iter().filter_map(writes).filter(|name| !listed.contains(&name.as_str())).collect()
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
        let manifest = "[package]\nname = \"weft-agent\"\n\n[dependencies]\ntracing.workspace = true\n\
                        weft-new = { workspace = true }\nweft-quiet.workspace = true\n\n\
                        [dev-dependencies]\nweft-test.workspace = true\n";
        write("bins/agent/Cargo.toml", manifest);
        write("bins/agent/src/lib.rs", "tracing::info!(\"up\");");
        write("crates/new/src/deep/er.rs", "use tracing::warn;");
        write("crates/quiet/src/lib.rs", "// says nothing");
        write("crates/test/src/lib.rs", "tracing::info!(\"of a test\");");
        let not_listed = |program| crates_not_listed(program, &root.path().join("bins/agent"));
        assert_eq!(not_listed(Program::Agent), ["weft_new"]);
        assert_eq!(not_listed(Program::Router), ["weft_agent", "weft_new"]);
    }
}
