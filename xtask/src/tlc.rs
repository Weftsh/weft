//! The TLA+ gate: TLC on the models a change reaches (`specs.rs`), through `tools/check-specs.sh`, with the machine to
//! itself. Beside the dashboard's browser features, which mostly wait on a browser, it slowed them 2.3 times on CI's
//! runner (where it slowed them a fifth on a machine with a whole core per processor), so a full run took longer.

use std::path::Path;

use crate::Result;
use crate::gates::{Mode, has_tool, missing, run, skip};
use crate::specs::{self, Specs};

/// The test of `tools/check-specs.sh --drop`: it needs TLC, so it is run here and not with the scripts' other tests.
pub(crate) const DROP_RULES_TEST: &str = "tools/drop-rules/drop_rules_test.py";

/// The arguments to `bash` that check the models `which` asks for, or `None` when there is nothing to check (said
/// why, or a missing Java skipped on a laptop).
fn command(root: &Path, mode: Mode, which: &Specs) -> Result<Option<Vec<String>>> {
    let models = match which {
        Specs::Skip => return skip("no spec changed").map(|()| None),
        Specs::All => Vec::new(),
        Specs::Touching(touched) => {
            let uses = specs::uses(&specs::sources(&root.join("specs/tla"))?);
            let models = specs::models_touching(&uses, touched);
            if models.is_empty() {
                return skip("no model reaches the specs that changed").map(|()| None);
            }
            println!("  models: {}", models.join(", "));
            models
        }
    };
    if !has_tool("java", &["-version"]) {
        return missing("java (for TLC)", mode).map(|()| None);
    }
    Ok(Some(std::iter::once("tools/check-specs.sh".to_owned()).chain(models).collect()))
}

/// The models `which` asks for, checked now, and with `drop_rules` the test of `tools/check-specs.sh --drop`, which
/// lists the rules of a model that no claim would miss: that is run by hand, so CI only tests it, when it changed.
pub(crate) fn check(root: &Path, mode: Mode, which: &Specs, drop_rules: bool) -> Result {
    if let Some(args) = command(root, mode, which)? {
        run(root, "bash", &args.iter().map(String::as_str).collect::<Vec<_>>())?;
    }
    if !drop_rules {
        return Ok(());
    }
    if !has_tool("java", &["-version"]) {
        return missing("java (for TLC)", mode);
    }
    run(root, "python3", &[DROP_RULES_TEST])
}
