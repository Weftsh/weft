//! Static gate: no step of a scenario begins `within N seconds` (#918). Three did, and none of the numbers was promised
//! to anyone: each was how long the test waited, sized for a quiet machine, so a slow one failed the scenario while the
//! code was right, and the wait could not be made longer without changing what the scenario says.
//!
//! It reads how a step begins. A number of seconds further on in one, such as an error's own words, is what the scenario
//! is about.
//!
//! Nor does one of the dashboard's expect words for a time that are over within seconds, "just now" or "5 seconds ago"
//! (#2020): a busy machine draws them too late, and no wait brings them back. A text or a table below a step is not
//! read, nor what a step has in its own TypeScript.

use std::collections::BTreeSet;
use std::path::Path;

use crate::scenarios::{Step, read};

pub(crate) fn shape(root: &Path, files: &[String]) -> Vec<String> {
    let features = files.iter().filter(|f| f.starts_with("specs/features/") && f.ends_with(".feature"));
    features
        .filter_map(|file| Some((file, std::fs::read_to_string(root.join(file)).ok()?)))
        .flat_map(|(file, text)| problems(file, &text))
        .collect()
}

/// What is wrong with the steps of the feature file `file`, which holds `text`.
fn problems(file: &str, text: &str) -> Vec<String> {
    let steps: Vec<Step> = read(text).into_iter().flat_map(|scenario| scenario.steps).collect();
    let timed = each(&steps, |step| waits(&step.text)).into_iter().map(|step| {
        format!(
            "{file}: the step `{step}` begins with how long the test waits, which nobody was promised, and fails on a \
             slow machine: say what comes to be, and let the step wait for that, with `ANSWERED_WITHIN` \
             (crates/features/src/steps/https.rs) only to end a hang"
        )
    });
    // Elsewhere the clock is the test's own, and stands still until the test moves it.
    let in_a_browser = file.starts_with("specs/features/dashboard/");
    let soon_over = each(&steps, |step| in_a_browser && step.kind == "then" && passes(&step.text));
    let soon_over = soon_over.into_iter().map(|step| {
        format!(
            "{file}: the step `{step}` expects words for a time that are over within five seconds and do not come back, \
             so it fails on a slow machine: let the step take the time in whichever words it has by then (as \
             `saysHowLongAgo` in web/dashboard/tests/steps/servers.ts), and hold the exact words in a unit test with a \
             fixed `now`"
        )
    });
    timed.chain(soon_over).collect()
}

/// The words of the `steps` that `is` says, each once however many scenarios have it.
fn each(steps: &[Step], is: impl Fn(&Step) -> bool) -> BTreeSet<&str> {
    steps.iter().filter(|step| is(step)).map(|step| step.text.as_str()).collect()
}

fn waits(step: &str) -> bool {
    let mut words = step.split_whitespace();
    let within = words.next().is_some_and(|word| word.eq_ignore_ascii_case("within"));
    // The number, in figures or in words.
    within && words.nth(1).is_some_and(|word| matches!(word.trim_end_matches(','), "second" | "seconds"))
}

/// Whether a text the step has between quotes says "just now", or "ago" of a number of seconds.
fn passes(step: &str) -> bool {
    // A quote inside such a text is written with a `\` before it, and does not end it.
    let step = step.replace(r"\\", " ").replace("\\\"", " ").replace(r"\'", " ").to_lowercase();
    quoted(&step).into_iter().any(|quoted| {
        let words: Vec<_> = quoted.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect();
        words.windows(2).any(|pair| matches!(pair, ["just", "now"] | ["second" | "seconds", "ago"]))
    })
}

/// The texts a step has between `"` and `"`, or between `'` and `'`: a `{string}` takes both.
fn quoted(step: &str) -> Vec<&str> {
    let (mut texts, mut before, mut rest) = (Vec::new(), ' ', step.chars());
    while let Some(c) = rest.next() {
        let end = match c {
            '"' => rest.as_str().find(c),
            // The one in "operator's" is no quote, nor the one in `"web"'s`.
            '\'' if before.is_whitespace() || before == '(' => closing(rest.as_str()),
            _ => None,
        };
        before = c;
        if let Some((text, after)) = end.and_then(|end| rest.as_str().split_at_checked(end)) {
            texts.push(text);
            rest = after.chars();
            rest.next();
        }
    }
    texts
}

/// Where the `'` is that ends the text `from` begins with: one before a letter or a figure is an apostrophe.
fn closing(from: &str) -> Option<usize> {
    let apostrophe =
        |at: usize| from.get(at + 1..).is_some_and(|after| after.starts_with(char::is_alphanumeric));
    from.match_indices('\'').map(|(at, _)| at).find(|at| !apostrophe(*at))
}

#[cfg(test)]
#[path = "timed_steps_tests.rs"]
mod tests;
