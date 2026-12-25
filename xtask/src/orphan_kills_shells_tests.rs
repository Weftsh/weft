use super::{found_in, scanned};

fn refused(file: &str, text: &str) -> usize {
    found_in(file, text).len()
}

/// `down.sh` line 11 and `docs/e2e.md` line 1168 at 42c1c0bf, which ended the shells of those who ran them.
#[test]
fn refuses_the_lines_that_ended_their_own_shell() {
    let found = found_in("tools/e2e/down.sh", "set -u\npkill -f \"$BIN/weft-\" 2>/dev/null\n");
    assert_eq!(found.len(), 1, "{found:?}");
    for said in
        ["tools/e2e/down.sh:2:", "the shell that runs it", "pkill -x weft-agent", "pkill -f \"^$BIN/weft-\""]
    {
        assert!(found[0].contains(said), "{said}: {found:?}");
    }
    let flow = "pkill -f target/debug/weft-agent    # nothing restarts the app now (the agent leaves once its held claim ends)";
    assert_eq!(refused("docs/e2e.md", flow), 1);
}

#[test]
fn passes_their_fixes() {
    for line in [
        "pkill -f \"^$BIN/weft-\" 2>/dev/null",
        "pkill -KILL -f \"^$tree/target/debug/weft-\" 2>/dev/null; sleep 0.5",
        "pkill -f \"^[^ ]*python[^ ]* [^ ]*moto_server -H 127.0.0.1 -p 4705\" 2>/dev/null",
        "bash -c \"pkill -f \\\"^$BIN/weft-\\\"\"",
        "pkill -x weft-agent    # nothing restarts the app now (the agent leaves once its held claim ends)",
        "pkill -KILL -u weft 2>/dev/null || true",
        "# never `pkill -f weft-agent` here",
        "sleep 1 # not pkill -f weft-agent",
        "echo \"$*\" >> pkill.log; command -v pkill || true; rm -f x",
        "pkill -x weft-agent; grep -f patterns file",
    ] {
        assert_eq!(refused("tools/a.sh", line), 0, "{line}");
    }
    assert_eq!(refused("docs/e2e.md", "stop the agent (`pkill -x weft-agent`), set"), 0);
}

#[test]
fn refuses_every_way_to_write_it() {
    for line in [
        "pkill -KILL -f \"$tree/target/debug/weft-\"",
        "pkill -f -KILL weft-agent",
        "pkill -9 -fx weft-agent",
        "pkill --full weft-agent",
        "pkill --signal KILL -f weft-agent",
        "pkill -fu weft server.py",
        "pkill -u ^weft -f server.py",
        "sleep 1; /usr/bin/pkill -f 'http.server 80 '",
        "x=$(pkill -f weft-agent)",
        "pkill -f \\",
    ] {
        assert_eq!(refused("tools/a.sh", line), 1, "{line}");
    }
    assert_eq!(refused("docs/e2e/74-edge-mode.md", "# 74. Stop the agent (`pkill -f weft-agent`), set"), 1);
    let step = "jobs:\n  a:\n    steps:\n      - run: pkill -f weft-agent\n      - run: |\n          pkill -f server.py\n";
    assert_eq!(refused(".github/workflows/heavy.yml", step), 2);
}

#[test]
fn reads_scripts_workflows_and_the_flows() {
    let flows = ["docs/e2e.md", "docs/e2e/74-edge-mode.md"];
    for file in ["tools/e2e/down.sh", "install/install.sh", ".github/workflows/ci.yml"].iter().chain(&flows) {
        assert!(scanned(file), "{file}");
    }
    assert!(!scanned("docs/working/known-fixes.md"));
}

/// The walk's steps passed here once they had moved from heavy.yml into an action (#681).
#[test]
fn reads_the_steps_of_a_workflow_and_of_an_action_of_ours() {
    let root = std::env::temp_dir().join(format!("xtask-own-shell-{}", std::process::id()));
    let step = "runs:\n  using: composite\n  steps:\n    - shell: bash\n      run: pkill -f weft-\n";
    for file in [".github/workflows/heavy.yml", ".github/actions/walk/action.yml"] {
        let path = root.join(file);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, step).unwrap();
        let found = super::shape(&root, &[file.to_owned()]);
        assert_eq!(found.len(), 1, "{file}: {found:?}");
        assert!(found[0].starts_with(&format!("{file}:5: ")), "{found:?}");
    }
    std::fs::remove_dir_all(&root).unwrap();
}
