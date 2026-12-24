//! Which scenarios a run is asked for. `WEFT_FEATURE=<name>` is those of the features whose file name holds it, and
//! `WEFT_SCENARIO=<file>:<line>,...` is those that stand at these places and no others. A name for which this runner has
//! no scenario ran none of them and passed, and nothing said which runner does have them. Now that fails and says so.

use std::collections::BTreeSet;
use std::fmt;
use std::path::Path;
use std::sync::{Arc, Mutex};

use cucumber::gherkin::{Feature, Scenario};

use crate::scripted::SCRIPTED;

const FOLDER: &str = "specs/features/";

/// The scenarios asked for, and what was met of them. Its clones share what they met.
#[derive(Debug, Clone)]
pub(crate) struct Only {
    asked: Asked,
    met: Arc<Mutex<Met>>,
}

#[derive(Debug, Clone)]
enum Asked {
    /// Those of each file with this in its name: all of them, when it is empty.
    Name(String),
    Places(Vec<Place>),
}

#[derive(Debug, Default)]
struct Met {
    /// Each file or place asked for that this runner ran something of.
    ran: BTreeSet<String>,
    /// Each file or place asked for with a scenario that is not this runner's, with its folder, and what runs that one.
    /// Two folders have a file of one name, and one file may be run in two ways: each is kept.
    elsewhere: BTreeSet<(String, String)>,
}

/// Where a scenario stands: its file under `specs/features`, and the line of its `Scenario:` or of its row of
/// `Examples`. Written as a path from the root, which `WEFT_SCENARIO` takes.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Place {
    file: String,
    line: usize,
}

impl Place {
    fn named(text: &str) -> Result<Self, String> {
        let place = text.rsplit_once(':').and_then(|(file, line)| {
            let file = file.strip_prefix(FOLDER).unwrap_or(file).to_owned();
            Some(Self { file, line: line.parse().ok()? })
        });
        place.filter(|place| Path::new(&place.file).extension().is_some_and(|is| is == "feature")).ok_or_else(|| {
            format!("WEFT_SCENARIO has {text:?}: want `<file>:<line>` like replicas.feature:46, with commas between them")
        })
    }

    pub(crate) fn of(feature: &Feature, scenario: &Scenario) -> Self {
        let path = feature.path.as_deref().unwrap_or(Path::new(""));
        Self { file: under_features(path), line: line(path, scenario) }
    }
}

impl fmt::Display for Place {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{FOLDER}{}:{}", self.file, self.line)
    }
}

/// The line `scenario` stands on in the file at `path`. Cucumber gives a row of `Examples` the line it would have if
/// its table began right below `Examples:` and had no comment and no empty line in it, so the file is asked.
fn line(path: &Path, scenario: &Scenario) -> usize {
    let counted = scenario.position.line;
    let Some(examples) = scenario.examples.first() else { return counted };
    // The table's header is row 0, and the first scenario's row is 1.
    let row = counted - examples.position.line - 1;
    let text = std::fs::read_to_string(path).unwrap();
    let below = (1..).zip(text.lines()).skip(examples.position.line);
    below.filter(|(_, said)| said.trim_start().starts_with('|')).nth(row).unwrap().0
}

impl Only {
    pub(crate) fn named(name: &str) -> Self {
        Self { asked: Asked::Name(name.to_owned()), met: Arc::default() }
    }

    /// What `WEFT_FEATURE` and `WEFT_SCENARIO` ask for together, the second being nothing when it is not set.
    pub(crate) fn asked(feature: &str, scenarios: Option<&str>) -> Result<Self, String> {
        let Some(scenarios) = scenarios else { return Ok(Self::named(feature)) };
        if !feature.is_empty() {
            return Err("WEFT_FEATURE and WEFT_SCENARIO are both set: give one of them".to_owned());
        }
        let places = scenarios.split(',').map(|text| Place::named(text.trim())).collect::<Result<_, _>>()?;
        Ok(Self { asked: Asked::Places(places), met: Arc::default() })
    }

    /// Whether this runner runs `scenario` of `feature`, by its own tags and its feature's.
    pub(crate) fn runs(&self, feature: &Feature, scenario: &Scenario) -> bool {
        let Some(path) = feature.path.as_deref() else { return false };
        let file = under_features(path);
        let asked = match &self.asked {
            Asked::Name(name) => {
                path.file_name().unwrap_or_default().to_string_lossy().contains(name).then_some(file)
            }
            Asked::Places(places) => places
                .iter()
                .any(|place| place.file == file)
                .then(|| Place::of(feature, scenario))
                .filter(|place| places.contains(place))
                .map(|place| place.to_string()),
        };
        let Some(asked) = asked else { return false };
        let elsewhere = feature.tags.iter().chain(&scenario.tags).find_map(|tag| elsewhere(path, tag));
        let mut met = self.met.lock().unwrap();
        let Some(elsewhere) = elsewhere else {
            met.ran.insert(asked);
            return true;
        };
        met.elsewhere.insert((asked, elsewhere));
        false
    }

    /// Why what was asked for ran nothing, and what to do instead: a name none of whose files did, or each place that
    /// did not. Nothing when all is well, or nothing was asked for.
    pub(crate) fn refused(&self) -> Option<String> {
        let met = self.met.lock().unwrap();
        match &self.asked {
            Asked::Name(name) => met.refused_name(name),
            Asked::Places(places) => met.refused_places(places),
        }
    }
}

impl Met {
    fn refused_name(&self, name: &str) -> Option<String> {
        if name.is_empty() || !self.ran.is_empty() {
            return None;
        }
        if self.elsewhere.is_empty() {
            return Some(format!(
                "WEFT_FEATURE={name} ran nothing: no scenario is in a file with {name:?} in its name. Give a part of the \
                 name of one that `grep -rlE '^ *Scenario' specs/features` lists; the others hold a description alone"
            ));
        }
        let files: Vec<String> =
            self.elsewhere.iter().map(|(file, how)| format!("  {file}: {how}")).collect();
        Some(format!(
            "WEFT_FEATURE={name} ran nothing here. What has it is run elsewhere:\n{}",
            files.join("\n")
        ))
    }

    fn refused_places(&self, places: &[Place]) -> Option<String> {
        let places = places.iter().map(Place::to_string).filter(|place| !self.ran.contains(place));
        let refused: Vec<String> = places
            .map(|place| {
                let how =
                    self.elsewhere.iter().find_map(|(met, how)| (*met == place).then_some(how.as_str()));
                let none =
                    "no scenario stands there: give the line of a `Scenario:`, or of a row of `Examples`";
                format!("  {place}: {}", how.unwrap_or(none))
            })
            .collect();
        (!refused.is_empty())
            .then(|| format!("WEFT_SCENARIO: these did not run here:\n{}", refused.join("\n")))
    }
}

/// The file at `path` as it is named under `specs/features`: `dashboard/guardrails.feature`.
fn under_features(path: &Path) -> String {
    let path = path.to_string_lossy();
    path.rsplit_once(FOLDER).map_or(&*path, |(_, file)| file).to_owned()
}

/// What runs a scenario of the feature at `path` that is tagged `tag`, where that is not this runner.
fn elsewhere(path: &Path, tag: &str) -> Option<String> {
    if tag == "pending" {
        return Some("nothing runs it yet, it is @pending".to_owned());
    }
    if tag == "browser" {
        // specs/features/dashboard is run by web/dashboard, and specs/features/site by web/site.
        let web = path.parent().and_then(Path::file_name).unwrap_or_default().to_string_lossy();
        let name = path.file_stem().unwrap_or_default().to_string_lossy();
        return Some(format!(
            "Playwright runs it, in a browser: `cargo build -p weft-control-plane`, then in web/{web} `pnpm build && \
             pnpm exec bddgen && pnpm exec playwright test {name}`"
        ));
    }
    let (_, script) = SCRIPTED.iter().find(|(scripted, _)| tag == *scripted)?;
    Some(format!("{script} carries it out"))
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use cucumber::World as _;
    use cucumber::gherkin::{Feature, GherkinEnv};

    use super::{Only, Place};
    use crate::world::Weft;

    /// A file at `path` with one scenario, on line 2, that has these tags.
    fn file(path: &str, tags: &[&str]) -> Feature {
        let text = "Feature: One\n  Scenario: Alone\n    Given a step\n";
        let mut feature = Feature::parse(text, GherkinEnv::default()).unwrap();
        feature.path = Some(path.into());
        feature.scenarios[0].tags = tags.iter().map(|tag| (*tag).to_owned()).collect();
        feature
    }

    /// Which of these files' scenarios ran, and what the runner says at its end, having met them all.
    fn ran<'a>(only: &Only, met: &[(&'a str, &[&str])]) -> (Vec<&'a str>, Option<String>) {
        let runs = |(path, tags): &&(&str, &[&str])| {
            let feature = file(path, tags);
            only.clone().runs(&feature, &feature.scenarios[0])
        };
        (met.iter().filter(runs).map(|(path, _)| *path).collect(), only.refused())
    }

    fn said(name: &str, met: &[(&str, &[&str])]) -> Option<String> {
        ran(&Only::named(name), met).1
    }

    fn at(places: &str, met: &[(&'static str, &[&str])]) -> (Vec<&'static str>, Option<String>) {
        ran(&Only::asked("", Some(places)).unwrap(), met)
    }

    const TIMELINE: (&str, &[&str]) = ("specs/features/dashboard/live-run-timeline.feature", &["browser"]);
    const REPLICAS: (&str, &[&str]) = ("specs/features/replicas.feature", &[]);

    #[test]
    fn a_browser_feature_is_refused_with_the_command_that_runs_it() {
        // `WEFT_FEATURE=live-run-timeline` said "0 scenarios" and passed.
        let said = said("live-run-timeline", &[REPLICAS, TIMELINE]).unwrap();
        assert!(said.contains("in web/dashboard `pnpm build && pnpm exec bddgen"), "{said}");
        assert!(said.contains("playwright test live-run-timeline`"), "{said}");
        assert!(!said.contains("replicas"), "{said}");
    }

    #[test]
    fn files_of_one_name_in_two_folders_are_both_named() {
        // `WEFT_FEATURE=guardrails` named web/site alone, which passed without the dashboard's.
        let site: (&str, &[&str]) = ("/weft/specs/features/site/guardrails.feature", &["browser"]);
        let dashboard: (&str, &[&str]) = ("/weft/specs/features/dashboard/guardrails.feature", &["browser"]);
        for met in [[site, dashboard], [dashboard, site]] {
            let said = said("guardrails", &met).unwrap();
            assert!(said.contains("\n  dashboard/guardrails.feature: "), "{said}");
            assert!(said.contains("in web/dashboard `"), "{said}");
            assert!(said.contains("\n  site/guardrails.feature: "), "{said}");
            assert!(said.contains("in web/site `"), "{said}");
        }
    }

    #[test]
    fn a_file_run_in_two_ways_names_both() {
        let path = "specs/features/dashboard/later.feature";
        let said =
            said("later", &[(path, &["browser"]), (path, &["pending"]), (path, &["browser"])]).unwrap();
        assert!(said.contains("@pending"), "{said}");
        assert_eq!(said.matches("in web/dashboard `").count(), 1, "{said}");
    }

    #[test]
    fn a_name_that_met_no_scenario_is_refused_without_saying_there_is_no_such_file() {
        // The runner never meets a file that holds a description alone, as error-tracking.feature did; replicsa is a
        // typing mistake.
        for name in ["error-tracking", "replicsa"] {
            let said = said(name, &[REPLICAS, TIMELINE]).unwrap();
            assert!(said.contains(&format!("no scenario is in a file with {name:?} in its name")), "{said}");
            assert!(!said.contains("no file"), "{said}");
        }
    }

    #[test]
    fn a_scripts_feature_names_its_script_and_a_pending_one_says_so() {
        let load = said("load", &[("specs/features/load.feature", &["load"])]).unwrap();
        assert!(load.contains("load.feature: tools/load-test.sh carries it out"), "{load}");
        let pending = said("later", &[("specs/features/later.feature", &["pending"])]).unwrap();
        assert!(pending.contains("@pending"), "{pending}");
    }

    #[test]
    fn a_name_that_ran_something_is_not_refused_nor_is_no_name() {
        assert_eq!(said("re", &[REPLICAS, TIMELINE]), None);
        assert_eq!(said("", &[TIMELINE]), None);
    }

    const SITE: (&str, &[&str]) = ("/weft/specs/features/site/replicas.feature", &["browser"]);
    const SPREADS: (&str, &[&str]) = ("/weft/specs/features/spreads.feature", &[]);

    #[test]
    fn a_place_runs_the_scenario_that_stands_there_and_no_other() {
        for name in ["replicas.feature:2", "specs/features/replicas.feature:2"] {
            assert_eq!(at(name, &[SITE, REPLICAS, SPREADS]), (vec![REPLICAS.0], None), "{name}");
        }
        let both = at("spreads.feature:2, replicas.feature:2", &[SITE, REPLICAS, SPREADS]);
        assert_eq!(both, (vec![REPLICAS.0, SPREADS.0], None));
    }

    #[test]
    fn a_place_with_no_scenario_is_refused_by_name_also_beside_a_right_one() {
        let (ran, said) = at("replicas.feature:2,replicas.feature:3,licas.feature:2", &[REPLICAS]);
        let said = said.unwrap();
        assert_eq!(ran, [REPLICAS.0]);
        assert!(said.contains("\n  specs/features/replicas.feature:3: no scenario stands there"), "{said}");
        assert!(said.contains("\n  specs/features/licas.feature:2: no scenario stands there"), "{said}");
        assert!(!said.contains("replicas.feature:2"), "{said}");
    }

    #[test]
    fn a_name_without_a_folder_is_never_a_file_in_one() {
        let (ran, said) = at("replicas.feature:2", &[SITE]);
        assert!(ran.is_empty());
        assert!(said.unwrap().contains("specs/features/replicas.feature:2: no scenario stands there"));
    }

    #[test]
    fn a_place_another_runner_has_is_refused_with_what_runs_it() {
        let load: (&str, &[&str]) = ("specs/features/load.feature", &["load"]);
        let asked = "specs/features/site/replicas.feature:2,load.feature:2,replicas.feature:2";
        let (ran, said) = at(asked, &[SITE, load, REPLICAS]);
        let said = said.unwrap();
        assert_eq!(ran, [REPLICAS.0]);
        assert!(said.contains("site/replicas.feature:2: Playwright runs it, in a browser: "), "{said}");
        assert!(said.contains("load.feature:2: tools/load-test.sh carries it out"), "{said}");
    }

    #[test]
    fn what_is_no_place_is_refused_and_so_are_both_variables_together() {
        for wrong in
            ["", "replicas", "replicas.feature", "replicas.feature:", "replicas:46", "a.feature:4x", ":4"]
        {
            for list in [wrong.to_owned(), format!("replicas.feature:2,{wrong}")] {
                let refused = Only::asked("", Some(&list)).unwrap_err();
                assert!(refused.contains(&format!("{wrong:?}: want `<file>:<line>`")), "{list}: {refused}");
            }
        }
        let refused = Only::asked("replicas", Some("replicas.feature:2")).unwrap_err();
        assert!(refused.contains("WEFT_FEATURE and WEFT_SCENARIO are both set"), "{refused}");
    }

    /// Meets every scenario of the real folder as the run does, starting none.
    fn real(meet: impl Fn(&Feature, &cucumber::gherkin::Scenario) + 'static) {
        let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        runtime.block_on(Weft::cucumber().with_default_cli().filter_run(
            crate::FEATURES,
            move |feature, _rule, scenario| {
                meet(feature, scenario);
                false
            },
        ));
    }

    /// A mistake here would leave scenarios out of CI, which would stay green.
    #[test]
    fn every_scenario_runs_when_none_is_asked_for_and_each_can_be_asked_for_by_its_place() {
        let (whole, found) = (Only::asked("", None).unwrap(), Arc::new(Mutex::new(Vec::new())));
        let seen = Arc::clone(&found);
        real(move |feature, scenario| {
            let ours = !feature.tags.iter().chain(&scenario.tags).any(|tag| {
                ["pending", "browser"].contains(&&**tag)
                    || crate::scripted::SCRIPTED.iter().any(|(is, _)| is == tag)
            });
            assert_eq!(whole.runs(feature, scenario), ours, "{}", scenario.name);
            let place = Place::of(feature, scenario);
            let text = std::fs::read_to_string(feature.path.as_deref().unwrap()).unwrap();
            let said = text.lines().nth(place.line - 1).unwrap().trim();
            assert!(
                said.starts_with(if scenario.examples.is_empty() { "Scenario" } else { "|" }),
                "{place}: {said}"
            );
            if ours {
                seen.lock().unwrap().push(place.to_string());
            }
        });
        let places = found.lock().unwrap().clone();
        assert!(places.len() > 500, "only {} scenarios were met", places.len());
        let (asked, again) =
            (Only::asked("", Some(&places.join(","))).unwrap(), Arc::new(Mutex::new(Vec::new())));
        let (only, seen) = (asked.clone(), Arc::clone(&again));
        real(move |feature, scenario| {
            if only.runs(feature, scenario) {
                seen.lock().unwrap().push(Place::of(feature, scenario).to_string());
            }
        });
        let mut again = again.lock().unwrap().clone();
        let mut places = places;
        again.sort();
        places.sort();
        assert_eq!(again, places);
        assert_eq!(asked.refused(), None);
    }
}
