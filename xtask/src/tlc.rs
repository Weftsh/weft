//! The TLA+ gate: TLC on the models a change reaches (`specs.rs`), through `tools/check-specs.sh`. Alone it runs as
//! its own step; when the dashboard's gate runs too, it checks beside the dashboard's browser features, which mostly
//! wait on a browser, on one processor fewer than the machine has: together they take about the features' time,
//! where one after the other they took both (see "CI budget").

use std::path::Path;
use std::time::Instant;

use crate::Result;
use crate::background::Background;
use crate::gates::{Mode, has_tool, missing, run, skip};
use crate::specs::{self, Specs};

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

/// The models `which` asks for, checked now.
pub(crate) fn check(root: &Path, mode: Mode, which: &Specs) -> Result {
    let Some(args) = command(root, mode, which)? else { return Ok(()) };
    run(root, "bash", &args.iter().map(String::as_str).collect::<Vec<_>>())
}

/// TLC checking beside the dashboard's features: what it says is printed once it is done.
pub(crate) struct Beside(Background);

/// Starts checking the models `which` asks for in the background, leaving a processor to the browser. `None` when
/// there is nothing to check.
pub(crate) fn start_beside(root: &Path, mode: Mode, which: &Specs) -> Result<Option<Beside>> {
    println!("▶ TLA+ specs, beside the dashboard's features");
    let Some(args) = command(root, mode, which)? else { return Ok(None) };
    let jobs =
        std::thread::available_parallelism().map_or(1, |n| n.get().saturating_sub(1).max(1)).to_string();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let started = Background::start(root, "TLC", "bash", &args, &[("TLC_JOBS", jobs.as_str())])?;
    Ok(Some(Beside(started)))
}

impl Beside {
    /// Waits for TLC, prints what it said, and fails as its own gate when a model did not hold.
    pub(crate) fn finish(self) -> Result {
        let waited = Instant::now();
        let took = self.0.finish(true).map_err(|error| format!("gate `TLA+ specs` failed: {error}"))?;
        println!(
            "✓ TLA+ specs ({:.1}s, beside the dashboard; {:.1}s after it)",
            took.as_secs_f64(),
            waited.elapsed().as_secs_f64()
        );
        Ok(())
    }
}
