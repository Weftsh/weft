//! What `WEFT_FEATURE=<name>` asks for: only the features whose file name holds it. A name for which this runner has
//! no scenario ran none of them and passed, and nothing said which runner does have them. Now that fails and says so.

use std::collections::BTreeSet;
use std::path::Path;
use std::sync::{Arc, Mutex};

use crate::scripted::SCRIPTED;

/// The features asked for, and what was met of them. Its clones share what they met.
#[derive(Debug, Clone, Default)]
pub(crate) struct Only {
    name: String,
    met: Arc<Mutex<Met>>,
}

#[derive(Debug, Default)]
struct Met {
    ran: bool,
    /// Each file asked for with a scenario that is not this runner's, with its folder, and what runs that one. Two
    /// folders have a file of one name, and one file may be run in two ways: each is kept.
    elsewhere: BTreeSet<(String, String)>,
}

impl Only {
    pub(crate) fn named(name: &str) -> Self {
        Self { name: name.to_owned(), met: Arc::default() }
    }

    /// Whether this runner runs a scenario of the feature at `path`, with its own tags and its feature's.
    pub(crate) fn runs<'a>(&self, path: &Path, mut tags: impl Iterator<Item = &'a String>) -> bool {
        let file = path.file_name().unwrap_or_default().to_string_lossy();
        if !file.contains(&self.name) {
            return false;
        }
        let elsewhere = tags.find_map(|tag| elsewhere(path, tag));
        let mut met = self.met.lock().unwrap();
        let Some(elsewhere) = elsewhere else {
            met.ran = true;
            return true;
        };
        met.elsewhere.insert((under_features(path), elsewhere));
        false
    }

    /// Why the name asked for ran nothing, and what to do instead; nothing when it ran something, or none was asked for.
    pub(crate) fn ran_nothing(&self) -> Option<String> {
        let (name, met) = (&self.name, self.met.lock().unwrap());
        if name.is_empty() || met.ran {
            return None;
        }
        if met.elsewhere.is_empty() {
            return Some(format!(
                "WEFT_FEATURE={name} ran nothing: no scenario is in a file with {name:?} in its name. Give a part of the \
                 name of one that `grep -rlE '^ *Scenario' specs/features` lists; the others hold a description alone"
            ));
        }
        let files: Vec<String> = met.elsewhere.iter().map(|(file, how)| format!("  {file}: {how}")).collect();
        Some(format!(
            "WEFT_FEATURE={name} ran nothing here. What has it is run elsewhere:\n{}",
            files.join("\n")
        ))
    }
}

/// The file at `path` as it is named under `specs/features`: `dashboard/guardrails.feature`.
fn under_features(path: &Path) -> String {
    let path = path.to_string_lossy();
    path.rsplit_once("specs/features/").map_or(&*path, |(_, file)| file).to_owned()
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
    use super::Only;

    /// What the runner says at its end, having met the scenarios of these files with these tags.
    fn said(name: &str, met: &[(&str, &[&str])]) -> Option<String> {
        let only = Only::named(name);
        for (path, tags) in met {
            let tags: Vec<String> = tags.iter().map(|tag| (*tag).to_owned()).collect();
            only.clone().runs(path.as_ref(), tags.iter());
        }
        only.ran_nothing()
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
}
