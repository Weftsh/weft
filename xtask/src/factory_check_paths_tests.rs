//! Which changed files need the reviewer's `Architecture: sound`, asked of both scripts that hold a merge for it:
//! `tools/factory-check.sh` and the merger's `tools/factory/merge.py`. Where the two differ, a pull request waits for a
//! check that stays red, or merges on one that never looked.

use super::factory_check_tests::{NEW, NOT_SOUND, Said, check, comment, file, saying};
use super::own_tree;
use super::test_programs::program;

/// One for each part of the list, and of the two lists it was made from.
const NEEDS_IT: [&str; 54] = [
    "CLAUDE.md",
    "AGENTS.md",
    "REVIEW.md",
    "architecture.json",
    "rustfmt.toml",
    "rust-toolchain.toml",
    ".semgrepignore",
    "web/eslint.config.mjs",
    "web/dashboard/playwright.config.ts",
    "docs/working/flow.md",
    "docs/working/rules.md",
    ".claude/agents/review.md",
    ".cargo/config.toml",
    ".config/nextest.toml",
    ".githooks/pre-push",
    ".github/workflows/ci.yml",
    ".semgrep/secret-compared-with-eq.yml",
    ".unslop/clippy.toml",
    "xtask/src/gates.rs",
    "xtask/src/factory_check_tests.rs",
    "tools/lib/x.sh",
    "tools/lib/main-runs.sh",
    "tools/factory/claim.py",
    "tools/walk/x.mjs",
    "tools/walk/walked.sh",
    "tools/ci-wait.sh",
    "tools/cla-check.sh",
    "tools/factory-check.sh",
    "tools/factory-check/x.jq",
    "tools/check-specs.sh",
    "tools/pin-actions.sh",
    "tools/program-pins.sh",
    "tools/known.sh",
    "bins/cli/src/auth.rs",
    "crates/x/src/oauth.rs",
    "crates/x/src/sign_in.rs",
    "crates/x/src/session.rs",
    "crates/x/src/sessions/mod.rs",
    "crates/x/src/access.rs",
    "crates/x/src/authority.rs",
    "crates/x/src/authorized_keys.rs",
    "crates/x/src/permission.rs",
    "crates/x/src/team_permissions.rs",
    "crates/x/src/token.rs",
    "web/dashboard/src/Tokens.tsx",
    "crates/application/src/billing.rs",
    "crates/adapters/stripe/src/lib.rs",
    "crates/x/src/payment.rs",
    "crates/adapters/crypto/src/lib.rs",
    "crates/x/src/secret.rs",
    "crates/x/src/secrets-kept.rs",
    // In none of the folders whose tests and words are left out.
    "bins/cli/build/auth.rs",
    "docs/working/auth.md",
    "xtask/src/auth_tests.rs",
];

const NEEDS_NONE: [&str; 21] = [
    "README.md",
    "Cargo.toml",
    "crates/domain/src/lib.rs",
    // A pull request adds its own line to these two.
    "docs/working/known-fixes.md",
    ".github/cla-signatures.txt",
    "tools/walk/areas/shop.mjs",
    "tools/walk/recorded/shop.txt",
    "web/dashboard/CLAUDE.md",
    "crates/x/src/author.rs",
    // It speaks of sign-in, permissions, secrets or billing, and is no code that ships.
    "docs/auth.md",
    "specs/features/billing.feature",
    "skills/weft/secrets.md",
    "web/site/src/billing.astro",
    "crates/domain/src/session_tests.rs",
    "crates/domain/src/session_test.rs",
    "web/dashboard/src/tokens.test.ts",
    "crates/x/tests/auth.rs",
    "crates/x/src/auth/tests.rs",
    "crates/x/src/auth.snap",
    "crates/features/src/billing.rs",
    "crates/adapters/fakes/src/billing.rs",
];

/// The merger over the made-up GitHub of its own tests: for each path, its status and what the check says of it, what
/// `--act` does with a pull request that has both verdicts and no line, and the label it leaves.
const MERGER: &str = r#"
import sys
sys.path.insert(0, "tools/factory")
import merge_test

class Table(merge_test.Asked):
    def runTest(self):
        for row in sys.argv[1:]:
            path, status, check = row.split(" ")
            self.hub = merge_test.GitHub()
            self.hub.changes(path, status=status)
            self.hub.runs[2] = self.hub.check("factory", check)
            did = self.ask("--act").split(" ")[0]
            print(path, status, did, *self.hub.labels(), any(path in reason for reason in self.reasons))

Table().debug()
"#;

/// Whether the check lets in a pull request that adds these files, has both verdicts and lacks the line.
fn lets_in(name: &str, paths: &[&str]) -> bool {
    let files: Vec<String> = paths.iter().map(|path| file(path).replace("modified", "added")).collect();
    let (printed, ok) = check(&Said { name, changed: files.len(), files, ..Said::default() });
    assert!(ok || printed.contains(NOT_SOUND), "{paths:?}: {printed}");
    ok
}

/// What the merger does with each of these, once as a changed file and once as a new one.
fn merger(rows: &[(&str, &str)]) -> String {
    let rows = rows
        .iter()
        .flat_map(|(path, check)| ["modified", "added"].map(|status| format!("{path} {status} {check}")));
    let merges = own_tree::file("tools/factory/merge_test.py");
    let ran = program("python3")
        .args(["-I", "-B", "-c", MERGER])
        .args(rows)
        .current_dir(merges.ancestors().nth(3).unwrap())
        .output()
        .unwrap();
    assert!(ran.status.success(), "{}", String::from_utf8_lossy(&ran.stderr));
    String::from_utf8_lossy(&ran.stdout).into_owned()
}

#[test]
fn the_check_and_the_merger_ask_for_the_reviewers_line_for_the_same_files() {
    let let_in: Vec<&str> = NEEDS_IT.into_iter().filter(|path| lets_in("needs-it", &[path])).collect();
    assert!(let_in.is_empty(), "the check asks for no line for {let_in:?}");
    assert!(lets_in("needs-none", &NEEDS_NONE), "the check asks for a line for one of {NEEDS_NONE:?}");
    let (needs, none) = (NEEDS_IT.map(|path| (path, "failure")), NEEDS_NONE.map(|path| (path, "success")));
    for (rows, wanted) in
        [(&needs[..], " handed needs-review True"), (&none[..], " merged review-pass False")]
    {
        let did = merger(rows);
        assert_eq!(did.lines().count(), 2 * rows.len(), "{did}");
        let others: Vec<&str> = did.lines().filter(|did| !did.ends_with(wanted)).collect();
        assert!(others.is_empty(), "the merger, and not{wanted}: {others:#?}");
    }
}

/// What the merger's own reading of each of these reviews says, a line for each.
const READS: &str = r#"
import json, sys
sys.path.insert(0, "tools/factory")
import merge
for review in map(json.loads, sys.argv[1:]):
    print(merge.verdict([review], "VERDICT", review["user"]["login"])["sound"])
"#;

#[test]
fn the_check_and_the_merger_read_the_reviewers_line_the_same_way() {
    let table = [
        ("Architecture: sound", true),
        ("Architecture: sound  \\r\\nWhy.", true),
        ("Architecture: sound\\n\\nArchitecture: sound", true),
        ("Architecture: sound\\r\\nArchitecture: unsound", false),
        ("Architecture: not sound\\nArchitecture: sound", false),
        ("Architecture: sound, but for one thing", false),
        ("architecture: sound", false),
        ("- Architecture: sound", false),
        ("Sound.", false),
    ];
    let reviews = table.map(|(line, _)| saying("VERDICT: PASS", line));
    let merges = own_tree::file("tools/factory/merge.py");
    let ran = program("python3")
        .args(["-I", "-B", "-c", READS])
        .args(&reviews)
        .current_dir(merges.ancestors().nth(3).unwrap())
        .output()
        .unwrap();
    assert!(ran.status.success(), "{}", String::from_utf8_lossy(&ran.stderr));
    let printed = String::from_utf8_lossy(&ran.stdout).into_owned();
    let merger: Vec<bool> = printed.lines().map(|said| said == "True").collect();
    assert_eq!(merger, table.map(|(_, sound)| sound), "the merger: {printed}");
    for ((line, sound), review) in table.into_iter().zip(reviews) {
        let comments = vec![comment("TEST VERDICT: PASS", NEW), review];
        let (printed, ok) =
            check(&Said { name: "line", comments, files: vec![file("CLAUDE.md")], ..Said::default() });
        assert!(ok == sound && (ok || printed.contains(NOT_SOUND)), "the check, for {line:?}: {printed}");
    }
}

/// A checkout whose `merge.py` is this, or that has none.
fn without_the_function(name: &str, script: Option<&str>) {
    let dir = std::env::temp_dir().join(format!("xtask-unasked-{}-{name}", std::process::id()));
    std::fs::create_dir_all(dir.join("tools/factory")).unwrap();
    if let Some(text) = script {
        std::fs::write(dir.join("tools/factory/merge.py"), text).unwrap();
    }
    let (printed, ok) = check(&Said { name, checkout: Some(&dir), ..Said::default() });
    std::fs::remove_dir_all(&dir).unwrap();
    assert!(
        !ok && printed.contains("::error::What the changed files ask for could not be found out"),
        "{printed}"
    );
}

#[test]
fn a_function_that_cannot_be_asked_makes_the_check_red_and_never_reads_as_nothing_to_ask() {
    without_the_function("no-file", None);
    without_the_function("no-function", Some("x = 1\n"));
    without_the_function("raises", Some("def asked_of(*_):\n    raise ValueError('odd')\n"));
    without_the_function("says-nothing", Some("raise SystemExit(0)\n"));
    without_the_function("another-form", Some("def asked_of(*_):\n    return {}\n"));
}
