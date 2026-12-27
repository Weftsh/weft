use super::{found_in, past_its_namespace, scanned};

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
        "x=$(pkill -f \"^$BIN/weft-\")",
        "x=$(pkill -x weft-agent) y=$(grep -f patterns file)",
    ] {
        assert_eq!(refused("tools/a.sh", line), 0, "{line}");
    }
    assert_eq!(refused("docs/e2e.md", "stop the agent (`pkill -x weft-agent`), set"), 0);
    assert_eq!(refused("docs/e2e.md", "`pkill -x weft-agent`, not with `-f weft-agent`"), 0);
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
        // A substitution among the words does not end the command.
        "pkill -u $(id -u) -f weft-agent",
        "pkill -u $(id -u $(cat f)) -f weft-agent",
        "pkill -u `id -u` -f weft-agent",
    ] {
        assert_eq!(refused("tools/a.sh", line), 1, "{line}");
    }
    assert_eq!(refused("docs/e2e/74-edge-mode.md", "# 74. Stop the agent (`pkill -f weft-agent`), set"), 1);
    let step = "jobs:\n  a:\n    steps:\n      - run: pkill -f weft-agent\n      - run: |\n          pkill -f server.py\n";
    assert_eq!(refused(".github/workflows/heavy.yml", step), 2);
}

/// The lines of 7072e000 that ended a run of tools/e2e/edge.sh in a view of its own, as another stack was stopped.
#[test]
fn refuses_a_stop_that_reaches_into_another_process_namespace() {
    let programs = "weft_e2e_stop_programs() { pkill -f \"^$ROOT/target/[^/ ]+/weft-\" 2>/dev/null; }";
    let found = past_its_namespace("tools/lib/e2e-stop.sh", &format!("set -u\n{programs}\n"));
    assert_eq!(found.len(), 1, "{found:?}");
    for said in
        ["tools/lib/e2e-stop.sh:2:", "a process namespace of its own", "weft_e2e_here pkill", "--ns=$$"]
    {
        assert!(found[0].contains(said), "{said}: {found:?}");
    }
    let running = "  for pid in $(pgrep -f '^(node )?/[^ ]*/(target/[^ /]+/weft-(control-plane|agent|router)|tools/e2e/[a-z0-9-]+\\.mjs)( |$)'); do";
    for (file, line) in [
        (
            "tools/lib/e2e-stop.sh",
            "pkill -f \"^[^ ]*python[^ ]* [^ ]*moto_server -H 127.0.0.1 -p 4705\" 2>/dev/null",
        ),
        (
            "tools/lib/e2e-stop.sh",
            "for pid in $(pgrep -f \"^$ROOT/target/[^/ ]+/weft-$name( |\\$)\" 2>/dev/null); do",
        ),
        ("tools/factory/stack.sh", running),
        ("tools/walk/run.sh", "  pkill -f \"^node $tree/tools/e2e/acme.mjs\" 2>/dev/null"),
        (
            "tools/walk/run.sh",
            "do pgrep -f \"^$tree/target/debug/weft-\" > /dev/null || break; sleep 0.2; done",
        ),
        ("tools/walk/run.sh", "  pkill -KILL -f \"^$tree/target/debug/weft-\" 2>/dev/null; sleep 0.5"),
    ] {
        assert_eq!(past_its_namespace(file, line).len(), 1, "{line}");
        let kept = line.replace(" -f ", " --ns=$$ --nslist=pid -f ");
        let ours = line.replace("pkill", "weft_e2e_here pkill").replace("pgrep", "weft_e2e_here pgrep");
        for line in [kept, ours] {
            assert_eq!(past_its_namespace(file, &line).len() + refused(file, &line), 0, "{line}");
        }
    }
}

#[test]
fn leaves_what_has_a_namespace_of_its_own_and_what_is_said_to_a_person() {
    for line in [
        "for id in $(pgrep -f \"^runc .*$WEFT_E2E/\" 2>/dev/null); do kill \"$id\" 2>/dev/null; done",
        "for id in $(pgrep -x pasta) $(pgrep -f '^sleep infinity$'); do :; done",
        "echo \"something else holds the port of: $taken (pgrep -af tools/e2e says what)\"",
    ] {
        assert_eq!(past_its_namespace("tools/walk/run.sh", line), Vec::<String>::new(), "{line}");
    }
    let elsewhere = "pkill -f \"^$ROOT/target/[^/ ]+/weft-\"";
    assert_eq!(past_its_namespace("docs/e2e.md", elsewhere), Vec::<String>::new());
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
