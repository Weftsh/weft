//! The TLA+ gate: TLC on the models a change reaches (`specs.rs`), through `tools/check-specs.sh`, with the machine to
//! itself. Beside the dashboard's browser features, which mostly wait on a browser, it slowed them 2.3 times on CI's
//! runner (where it slowed them a fifth on a machine with a whole core per processor), so a full run took longer.

use std::path::Path;

use crate::Result;
use crate::gates::{Mode, has_tool, missing, run, skip};
use crate::legs::Part;
use crate::specs::{self, Specs};

const SPECS: &str = "specs/tla";
/// How many configs CI gives one runner when it checks every model: about five minutes of the leg's fifteen. A model more
/// makes a part more in time, where one job for all of them outgrew its limit unseen (#1377).
const CONFIGS_A_PART: usize = 200;

/// How many runners CI checks every model on.
pub(crate) fn parts(root: &Path) -> Result<u8> {
    parts_for(specs::configs(&root.join(SPECS))?.len())
}

fn parts_for(configs: usize) -> Result<u8> {
    Ok(u8::try_from(configs.div_ceil(CONFIGS_A_PART).max(1))?)
}

/// The names of all models, or the `part` of them.
fn every_model(root: &Path, part: Part) -> Result<Vec<String>> {
    let mut models = specs::configs(&root.join(SPECS))?;
    models.dedup();
    Ok(part.share(models))
}

/// The arguments to `bash` that check the models `which` asks for, or the `part` of them, or `None` when there is nothing
/// to check (said why, or a missing Java skipped on a laptop).
fn command(root: &Path, mode: Mode, which: &Specs, part: Part) -> Result<Option<Vec<String>>> {
    let models = match which {
        Specs::Skip => return skip("no spec changed").map(|()| None),
        Specs::All => {
            let models = every_model(root, part)?;
            if models.is_empty() {
                return skip("no model falls in this part").map(|()| None);
            }
            models
        }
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
    Ok(Some(std::iter::once("tools/check-specs.sh".to_owned()).chain(models).collect()))
}

/// The models `which` asks for, or the `part` of them, checked now.
pub(crate) fn check(root: &Path, mode: Mode, which: &Specs, part: Part) -> Result {
    let Some(args) = command(root, mode, which, part)? else { return Ok(()) };
    run(root, "bash", &args.iter().map(String::as_str).collect::<Vec<_>>())
}

#[cfg(test)]
#[path = "tlc_tests.rs"]
mod tests;
