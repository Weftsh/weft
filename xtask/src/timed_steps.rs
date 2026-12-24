//! Static gate: no step of a scenario begins `within N seconds` (#918). Three did, and none of the numbers was promised
//! to anyone: each was how long the test waited, sized for a quiet machine, so a slow one failed the scenario while the
//! code was right, and the wait could not be made longer without changing what the scenario says.
//!
//! It reads how a step begins. A number of seconds further on in one, such as an error's own words, is what the scenario
//! is about.

use std::collections::BTreeSet;
use std::path::Path;

pub(crate) fn shape(root: &Path, files: &[String]) -> Vec<String> {
    let features = files.iter().filter(|f| f.starts_with("specs/features/") && f.ends_with(".feature"));
    features
        .filter_map(|file| Some((file, std::fs::read_to_string(root.join(file)).ok()?)))
        .flat_map(|(file, text)| {
            timed(&text).into_iter().map(move |step| {
                format!(
                    "{file}: the step `{step}` begins with how long the test waits, which nobody was promised, and fails \
                     on a slow machine: say what comes to be, and let the step wait for that, with `ANSWERED_WITHIN` \
                     (crates/features/src/steps/https.rs) only to end a hang"
                )
            })
        })
        .collect()
}

/// The steps of the feature file `text` that begin `within N seconds`, each once however many scenarios have it.
fn timed(text: &str) -> BTreeSet<String> {
    let scenarios = crate::scenarios::read(text);
    scenarios
        .into_iter()
        .flat_map(|scenario| scenario.steps)
        .map(|step| step.text)
        .filter(|s| waits(s))
        .collect()
}

fn waits(step: &str) -> bool {
    let mut words = step.split_whitespace();
    let within = words.next().is_some_and(|word| word.eq_ignore_ascii_case("within"));
    // The number, in figures or in words.
    within && words.nth(1).is_some_and(|word| matches!(word.trim_end_matches(','), "second" | "seconds"))
}

#[cfg(test)]
#[path = "timed_steps_tests.rs"]
mod tests;
