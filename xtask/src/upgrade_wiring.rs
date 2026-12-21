//! Upgrade-path startup wiring (decisions 0202, 0204): fails the static checks if the agent, runtime
//! service, or runc adapter stop calling the NOFILE raise/reconcile or pasta keepalive ensure at the
//! sites that fix already-provisioned servers without a reinstall.

use std::path::Path;

/// `(relative path, needles that must appear as live call sites)`.
const WIRING: &[(&str, &[&str])] = &[
    (
        "bins/agent/src/equip.rs",
        &["nofile_limit::raise_for_this_process()", "nofile_limit::reconcile_systemd_units()"],
    ),
    (
        "bins/agent/src/runtime_service.rs",
        &["nofile_limit::raise_for_this_process()", "nofile_limit::reconcile_systemd_units()"],
    ),
    // `connect` must ask before making a network; `()?` distinguishes the call from the definition.
    ("crates/adapters/runc/src/network.rs", &["ensure_keeps_tcp_alive()?"]),
    ("crates/adapters/runc/src/service.rs", &["crate::network::ensure_keeps_tcp_alive()?"]),
    ("crates/adapters/runc/src/runtime.rs", &["crate::network::ensure_keeps_tcp_alive()"]),
];

/// Holds the upgrade-path call sites that PRs #67 and #69 introduced.
pub(crate) fn shape(root: &Path) -> Vec<String> {
    let mut problems = Vec::new();
    for &(rel, needles) in WIRING {
        problems.extend(file_has(root, rel, needles));
    }
    problems
}

fn file_has(root: &Path, rel: &str, needles: &[&str]) -> Vec<String> {
    let text = match std::fs::read_to_string(root.join(rel)) {
        Ok(text) => text,
        Err(error) => return vec![format!("{rel} cannot be read: {error}")],
    };
    needles
        .iter()
        .filter(|needle| !text.contains(*needle))
        .map(|needle| {
            format!(
                "{rel}: missing `{needle}` (upgrade-path wiring: NOFILE raise/reconcile or pasta keepalive)"
            )
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn repo_root() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).parent().expect("workspace").to_path_buf()
    }

    fn scratch(label: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "weft-upgrade-wiring-{label}-{}-{}",
            std::process::id(),
            SystemTime::now().duration_since(UNIX_EPOCH).expect("clock").as_nanos()
        ));
        std::fs::create_dir_all(&dir).expect("mkdir");
        dir
    }

    #[test]
    fn upgrade_wiring_holds_on_this_tree() {
        assert_eq!(shape(&repo_root()), Vec::<String>::new());
    }

    #[test]
    fn reports_a_missing_call_site() {
        let dir = scratch("missing");
        let rel = "bins/agent/src/equip.rs";
        let path = dir.join(rel);
        std::fs::create_dir_all(path.parent().expect("parent")).expect("mkdir");
        std::fs::write(&path, "// no raise\n").expect("write");
        let problems = file_has(&dir, rel, &["nofile_limit::raise_for_this_process()"]);
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(problems.len(), 1, "{problems:?}");
        assert!(problems[0].contains("missing"), "{problems:?}");
    }
}
