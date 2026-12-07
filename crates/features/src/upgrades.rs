//! The scenarios tagged `@upgrade` are carried out by tools/upgrade-test.sh in the heavy suites (decision 0116), not
//! by this runner: it builds the releases before this one and runs each as a server does. So every step of theirs
//! must be one the script says as it holds, word for word, or the scenario would promise what nothing checks.

use std::path::Path;

const KEYWORDS: [&str; 5] = ["Given ", "When ", "Then ", "And ", "But "];

#[test]
fn every_upgrade_step_is_one_the_upgrade_test_says_holds() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let script = std::fs::read_to_string(root.join("tools/upgrade-test.sh")).unwrap();
    let mut steps = Vec::new();
    for entry in std::fs::read_dir(root.join("specs/features")).unwrap() {
        let path = entry.unwrap().path();
        let text = std::fs::read_to_string(&path).unwrap_or_default();
        if path.extension().is_some_and(|e| e == "feature") && text.lines().next() == Some("@upgrade") {
            steps.extend(
                text.lines()
                    .map(str::trim)
                    .filter(|line| KEYWORDS.iter().any(|keyword| line.starts_with(keyword)))
                    .map(str::to_owned),
            );
        }
    }
    assert!(steps.len() >= 5, "the upgrade scenario's steps were not found: {steps:?}");
    let unsaid: Vec<&String> =
        steps.iter().filter(|step| !script.contains(&format!("holds \"{step}\""))).collect();
    assert!(unsaid.is_empty(), "tools/upgrade-test.sh never says these hold: {unsaid:?}");
}
