//! The TLA+ gate: TLC on the models a change reaches (`specs.rs`), through `tools/check-specs.sh`, with the machine to
//! itself. Beside the dashboard's browser features, which mostly wait on a browser, it slowed them 2.3 times on CI's
//! runner (where it slowed them a fifth on a machine with a whole core per processor), so a full run took longer.

use std::path::Path;

use crate::Result;
use crate::gates::{Mode, has_tool, missing, run, skip};
use crate::legs::Part;
use crate::specs::{self, Specs};

/// The test of `tools/check-specs.sh --drop`: it needs TLC, so it is run here and not with the scripts' other tests.
pub(crate) const DROP_RULES_TEST: &str = "tools/drop-rules/drop_rules_test.py";

const SPECS: &str = "specs/tla";
/// How many configs CI gives one runner at most when it checks every model: at 2.5 s each there, some six minutes of the
/// leg's fifteen. More models get more runners, where one job for all of them outgrew its limit unseen (#1377).
const CONFIGS_A_PART: usize = 150;

/// How many runners CI checks every model on.
pub(crate) fn parts(root: &Path) -> Result<u8> {
    parts_for(specs::configs(&root.join(SPECS))?)
}

fn parts_for(configs: usize) -> Result<u8> {
    Ok(u8::try_from(configs.div_ceil(CONFIGS_A_PART).max(1))?)
}

/// The arguments to `bash` that check the models `which` asks for, or the `part` of them, or `None` when there is nothing
/// to check (said why, or a missing Java skipped on a laptop).
fn command(root: &Path, mode: Mode, which: &Specs, part: Part) -> Result<Option<Vec<String>>> {
    let models = match which {
        Specs::Skip => return skip("no spec changed").map(|()| None),
        Specs::All => Vec::new(),
        Specs::Touching(touched) => {
            let uses = specs::uses(&specs::sources(&root.join(SPECS))?);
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
    let script = ["tools/check-specs.sh".to_owned(), "--part".to_owned(), part.to_string()];
    Ok(Some(script.into_iter().chain(models).collect()))
}

/// The models `which` asks for, or the `part` of them, checked now.
pub(crate) fn check(root: &Path, mode: Mode, which: &Specs, part: Part) -> Result {
    let Some(args) = command(root, mode, which, part)? else { return Ok(()) };
    run(root, "bash", &args.iter().map(String::as_str).collect::<Vec<_>>())
}

/// The test of `tools/check-specs.sh --drop`, which lists the rules of a model that no claim would miss: that is run by
/// hand, so CI only tests it, when it changed. Half a minute, so it stays in the lint leg.
pub(crate) fn drop_rules(root: &Path, mode: Mode) -> Result {
    if !has_tool("java", &["-version"]) {
        return missing("java (for TLC)", mode);
    }
    run(root, "python3", &[DROP_RULES_TEST])
}

#[cfg(test)]
#[path = "tlc_tests.rs"]
mod tests;
