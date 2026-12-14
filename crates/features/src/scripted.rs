//! The scenarios tagged `@upgrade`, `@load`, `@cost`, `@chaos`, `@timed`, `@vms`, `@conformance` and `@stripe` are
//! carried out by scripts, not by this runner: tools/upgrade-test.sh builds the releases before this one and runs each
//! as a server does (decision 0116), tools/load-test.sh builds this one optimised and times it (decision 0118),
//! tools/cost-test.sh measures what its control plane uses for each server connected to it (decision 0162),
//! tools/chaos-test.sh cuts the connections between its binaries and kills them (decision 0121), tools/timed-test.sh
//! installs this one on a fresh server and times it (decision 0123), tools/vm-test.sh installs it on a fresh virtual
//! machine of each supported system (decision 0124), tools/conformance-test.sh deploys the vercel.json corpus with it
//! (decision 0131), and tools/stripe-test.sh bills a team through Stripe's test mode with its real webhooks (decision
//! 0125). So every step of theirs must be one its script says as it holds, word for word, or the scenario would promise
//! what nothing checks.

use std::path::Path;

const KEYWORDS: [&str; 5] = ["Given ", "When ", "Then ", "And ", "But "];

/// Each tag, and the script that carries out the scenarios it marks.
pub(crate) const SCRIPTED: [(&str, &str); 8] = [
    ("upgrade", "tools/upgrade-test.sh"),
    ("load", "tools/load-test.sh"),
    ("cost", "tools/cost-test.sh"),
    ("chaos", "tools/chaos-test.sh"),
    ("timed", "tools/timed-test.sh"),
    ("vms", "tools/vm-test.sh"),
    ("conformance", "tools/conformance-test.sh"),
    ("stripe", "tools/stripe-test.sh"),
];

#[test]
fn every_scripted_step_is_one_its_script_says_holds() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    for (tag, script) in SCRIPTED {
        let said = std::fs::read_to_string(root.join(script)).unwrap();
        let mut steps = Vec::new();
        for entry in std::fs::read_dir(root.join("specs/features")).unwrap() {
            let path = entry.unwrap().path();
            let text = std::fs::read_to_string(&path).unwrap_or_default();
            if path.extension().is_some_and(|e| e == "feature")
                && text.lines().next() == Some(&format!("@{tag}"))
            {
                steps.extend(
                    text.lines()
                        .map(str::trim)
                        .filter(|line| KEYWORDS.iter().any(|keyword| line.starts_with(keyword)))
                        .map(str::to_owned),
                );
            }
        }
        assert!(steps.len() >= 5, "the @{tag} scenario's steps were not found: {steps:?}");
        // In single quotes where the step holds a `$`, which double quotes would expand.
        let says = |step: &String| {
            said.contains(&format!("holds \"{step}\"")) || said.contains(&format!("holds '{step}'"))
        };
        let unsaid: Vec<&String> = steps.iter().filter(|step| !says(step)).collect();
        assert!(unsaid.is_empty(), "{script} never says these hold: {unsaid:?}");
    }
}
