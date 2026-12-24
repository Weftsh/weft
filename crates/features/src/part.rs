//! Which of the scenarios asked for this run carries out, when CI divides them over runners: `WEFT_FEATURE_PART=1/2` is
//! the first of two parts, and unset is all of them. All scenarios are one test, which nextest cannot divide.

use std::hash::{DefaultHasher, Hash as _, Hasher as _};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use cucumber::gherkin::{Feature, Scenario};

use crate::only::Only;

/// One of `of` equal parts of the scenarios, each run by a process of its own.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Part {
    nth: u64,
    of: u64,
}

impl Part {
    const WHOLE: Self = Self { nth: 1, of: 1 };

    /// The part `text` names (`2/3`), or the whole when it is empty.
    pub(crate) fn named(text: &str) -> Result<Self, String> {
        if text.is_empty() {
            return Ok(Self::WHOLE);
        }
        let parsed = text.split_once('/').and_then(|(nth, of)| Some((nth.parse().ok()?, of.parse().ok()?)));
        match parsed {
            Some((nth, of)) if (1..=of).contains(&nth) => Ok(Self { nth, of }),
            _ => Err(format!("WEFT_FEATURE_PART={text:?}: want one like 1/2")),
        }
    }

    /// Whether `scenario` of `feature` is in this part. It looks at the scenario alone (its file, its line, where each
    /// row of an outline has one, and its name), never at which others there are or were met before it. So whatever
    /// each process was asked for, a scenario is in exactly one of the parts.
    fn holds(self, feature: &Feature, scenario: &Scenario) -> bool {
        let mut hasher = DefaultHasher::new();
        // Not the folder: two runners may have the repository in different ones.
        feature.path.as_deref().and_then(std::path::Path::file_name).hash(&mut hasher);
        (scenario.position.line, &scenario.name).hash(&mut hasher);
        hasher.finish() % self.of == self.nth - 1
    }
}

/// The scenarios this run carries out: those asked for that are in its part. Its clones share what they counted.
#[derive(Debug, Clone)]
pub(crate) struct Share {
    only: Only,
    part: Part,
    asked: Arc<AtomicUsize>,
    given: Arc<AtomicUsize>,
}

impl Share {
    pub(crate) fn new(only: Only, part: Part) -> Self {
        Self { only, part, asked: Arc::default(), given: Arc::default() }
    }

    /// Whether this run carries out `scenario` of `feature`.
    pub(crate) fn runs(&self, feature: &Feature, scenario: &Scenario) -> bool {
        let tags = feature.tags.iter().chain(&scenario.tags);
        if !feature.path.as_deref().is_some_and(|path| self.only.runs(path, tags)) {
            return false;
        }
        self.asked.fetch_add(1, Ordering::Relaxed);
        let given = self.part.holds(feature, scenario);
        self.given.fetch_add(usize::from(given), Ordering::Relaxed);
        given
    }

    /// How many of the scenarios were in this part, for the run to say at its end; nothing when it ran them all.
    pub(crate) fn said(&self) -> Option<String> {
        let (asked, given) = (self.asked.load(Ordering::Relaxed), self.given.load(Ordering::Relaxed));
        let Part { nth, of } = self.part;
        (self.part != Part::WHOLE)
            .then(|| format!("specs/features, part {nth}/{of}: {given} of {asked} scenarios are in it"))
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::sync::{Arc, Mutex};

    use cucumber::World as _;

    use super::{Part, Share};
    use crate::only::Only;
    use crate::world::Weft;

    /// Meets every scenario of the real folder as the run does, starting none, in each of `shares`: what each says at
    /// its end, and in how many of them each scenario asked for was, by its file, line and name.
    fn met(shares: &[Share]) -> (Vec<Option<String>>, BTreeMap<String, usize>) {
        let found = Arc::new(Mutex::new(BTreeMap::new()));
        let (seen, each) = (Arc::clone(&found), shares.to_vec());
        let whole = Only::named("");
        let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        runtime.block_on(Weft::cucumber().with_default_cli().filter_run(
            crate::FEATURES,
            move |feature, _rule, scenario| {
                let path = feature.path.as_deref().unwrap();
                let holding = each.iter().filter(|share| share.runs(feature, scenario)).count();
                if whole.runs(path, feature.tags.iter().chain(&scenario.tags)) {
                    let key = format!("{}:{} {}", path.display(), scenario.position.line, scenario.name);
                    assert!(seen.lock().unwrap().insert(key.clone(), holding).is_none(), "met twice: {key}");
                }
                false
            },
        ));
        let found = found.lock().unwrap().clone();
        (shares.iter().map(Share::said).collect(), found)
    }

    fn shares(name: &str, of: u64) -> Vec<Share> {
        (1..=of)
            .map(|nth| Share::new(Only::named(name), Part::named(&format!("{nth}/{of}")).unwrap()))
            .collect()
    }

    /// A scenario in no part would be left out of CI, which would stay green.
    #[test]
    fn every_scenario_of_specs_features_is_in_exactly_one_part() {
        for of in [1, 2, 3] {
            let shares = shares("", of);
            let (_, found) = met(&shares);
            assert!(found.len() > 500, "only {} scenarios were met", found.len());
            let wrong: Vec<_> = found.iter().filter(|(_, parts)| **parts != 1).collect();
            assert!(wrong.is_empty(), "of {of} parts, not in exactly one: {wrong:?}");
            for share in &shares {
                let given = share.given.load(std::sync::atomic::Ordering::Relaxed);
                let even = found.len() / usize::try_from(of).unwrap();
                assert!(given.abs_diff(even) < found.len() / 10, "{given} in {share:?}, of {}", found.len());
            }
        }
    }

    #[test]
    fn a_part_says_how_many_scenarios_it_was_given_also_when_that_is_none() {
        // A file with one scenario: one of the parts has nothing to run, and nothing to complain of.
        let shares = shares("lone-scenario-of-its-file", 2);
        let feature = "Feature: One\n  Scenario: Alone\n    Given a step\n";
        let mut feature =
            cucumber::gherkin::Feature::parse(feature, cucumber::gherkin::GherkinEnv::default()).unwrap();
        feature.path = Some("specs/features/lone-scenario-of-its-file.feature".into());
        let given = shares.iter().filter(|share| share.runs(&feature, &feature.scenarios[0])).count();
        assert_eq!(given, 1);
        let mut said: Vec<String> = shares.iter().map(|share| share.said().unwrap()).collect();
        said.sort_by_key(|said| said.contains(": 1 of"));
        assert!(said[0].ends_with(": 0 of 1 scenarios are in it"), "{said:?}");
        assert!(said[1].ends_with(": 1 of 1 scenarios are in it"), "{said:?}");
        assert!(shares.iter().all(|share| share.only.ran_nothing().is_none()));
    }

    #[test]
    fn without_a_part_every_scenario_runs_and_nothing_is_said_of_parts() {
        let share = Share::new(Only::named(""), Part::named("").unwrap());
        let (said, found) = met(std::slice::from_ref(&share));
        assert!(found.values().all(|runs| *runs == 1));
        assert_eq!(said, [None]);
    }

    #[test]
    fn a_part_that_makes_no_sense_is_refused() {
        assert_eq!(Part::named("2/3").unwrap(), Part { nth: 2, of: 3 });
        for wrong in ["3", "0/2", "3/2", "0/0", "1/", "/2", "a/b", "-1/2", "1/2/3", " "] {
            let refused = Part::named(wrong).unwrap_err();
            assert!(refused.contains("want one like 1/2"), "{wrong}: {refused}");
        }
    }
}
