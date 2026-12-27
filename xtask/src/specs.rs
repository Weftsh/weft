//! Which TLA+ models a change reaches, so CI checks only those (see "CI budget"). A model is a `<Name>MC.tla`
//! with its configs (`<Name>MC.cfg`, `<Name>MC.must-fail*.cfg`); it reaches every module it extends or
//! instantiates, directly or not. TLC reads nothing else of the repo, so a model none of whose files changed gives
//! the answer it gave before.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use crate::Result;

/// What the TLA+ gate checks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Specs {
    /// No spec changed.
    Skip,
    /// The models that reach these changed modules (a file's name up to its first dot: `CloudLimit`,
    /// `CloudLimitMC` for `CloudLimitMC.must-fail-stale.cfg`).
    Touching(BTreeSet<String>),
    /// Every model: how the specs are checked changed, or what changed is unknown.
    All,
}

impl Specs {
    /// What changed files under `specs/tla/` ask for: nothing, where only what is said of a model changed.
    pub(crate) fn of(changed: &[String]) -> Self {
        let touched: BTreeSet<String> = changed
            .iter()
            .filter(|file| !is_said_of_a_model(file))
            .filter_map(|file| file.strip_prefix("specs/tla/"))
            .filter_map(|name| name.split('.').next())
            .filter(|module| !module.is_empty())
            .map(str::to_owned)
            .collect();
        if touched.is_empty() { Self::Skip } else { Self::Touching(touched) }
    }

    /// These, and `module`'s models too.
    pub(crate) fn with(self, module: &str) -> Self {
        match self {
            Self::Skip => Self::Touching(BTreeSet::from([module.to_owned()])),
            Self::Touching(mut touched) => {
                touched.insert(module.to_owned());
                Self::Touching(touched)
            }
            Self::All => Self::All,
        }
    }

    pub(crate) const fn runs(&self) -> bool {
        !matches!(self, Self::Skip)
    }

    /// What CI's lint leg checks of these: all but every model, which are too many for it and have a leg of their own.
    pub(crate) const fn beside_lint(&self) -> &Self {
        if self.in_their_own_leg() { &Self::Skip } else { self }
    }

    /// Whether CI divides them over runners of their own (#1377).
    pub(crate) const fn in_their_own_leg(&self) -> bool {
        matches!(self, Self::All)
    }
}

/// Whether `file` is the words beside a model, `<Name>.md`, which neither TLC nor any crate's test reads.
pub(crate) fn is_said_of_a_model(file: &str) -> bool {
    file.starts_with("specs/tla/") && file.ends_with(".md")
}

/// How many configs `dir` holds, those that must break too.
pub(crate) fn configs(dir: &Path) -> Result<usize> {
    let mut configs = 0;
    for entry in std::fs::read_dir(dir)? {
        configs += usize::from(entry?.path().extension().is_some_and(|e| e == "cfg"));
    }
    Ok(configs)
}

/// The modules each `.tla` source names after `EXTENDS` or `INSTANCE`, by module name.
pub(crate) fn uses(sources: &BTreeMap<String, String>) -> BTreeMap<String, BTreeSet<String>> {
    sources
        .iter()
        .map(|(module, text)| {
            let named = named(text)
                .split([',', ' ', '\t', '\n'])
                .map(|word| word.trim().to_owned())
                .filter(|word| sources.contains_key(word))
                .collect();
            (module.clone(), named)
        })
        .collect()
}

/// What follows each `EXTENDS` and `INSTANCE` in `text`, an `EXTENDS` list that ends a line with a comma read on
/// into the next.
fn named(text: &str) -> String {
    let mut named = String::new();
    let mut lines = text.lines();
    while let Some(line) = lines.next() {
        let line = line.trim_start();
        if let Some(mut rest) = line.strip_prefix("EXTENDS") {
            named.push_str(rest);
            while rest.trim_end().ends_with(',') {
                let Some(next) = lines.next() else { break };
                rest = next;
                named.push('\n');
                named.push_str(rest);
            }
        } else if let Some((_, rest)) = line.split_once("INSTANCE") {
            named.push_str(rest);
        }
        named.push('\n');
    }
    named
}

/// The models (`<Name>MC`) whose files, or a module they reach, are among `touched`, in order.
pub(crate) fn models_touching(
    uses: &BTreeMap<String, BTreeSet<String>>,
    touched: &BTreeSet<String>,
) -> Vec<String> {
    uses.keys()
        .filter(|module| module.ends_with("MC"))
        .filter(|model| reach(uses, model).iter().any(|module| touched.contains(module)))
        .cloned()
        .collect()
}

/// `module` and every module it reaches.
fn reach(uses: &BTreeMap<String, BTreeSet<String>>, module: &str) -> BTreeSet<String> {
    let mut seen = BTreeSet::from([module.to_owned()]);
    let mut frontier = vec![module.to_owned()];
    while let Some(next) = frontier.pop() {
        for used in uses.get(&next).into_iter().flatten() {
            if seen.insert(used.clone()) {
                frontier.push(used.clone());
            }
        }
    }
    seen
}

/// Every `.tla` file in `dir`, by module name.
pub(crate) fn sources(dir: &Path) -> Result<BTreeMap<String, String>> {
    let mut sources = BTreeMap::new();
    for entry in std::fs::read_dir(dir)? {
        let path = entry?.path();
        if path.extension().is_some_and(|e| e == "tla")
            && let Some(module) = path.file_stem().and_then(|s| s.to_str())
        {
            sources.insert(module.to_owned(), std::fs::read_to_string(&path)?);
        }
    }
    Ok(sources)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn files(names: &[&str]) -> Vec<String> {
        names.iter().map(|n| (*n).to_owned()).collect()
    }

    fn set(names: &[&str]) -> BTreeSet<String> {
        names.iter().map(|n| (*n).to_owned()).collect()
    }

    fn graph() -> BTreeMap<String, BTreeSet<String>> {
        let sources: BTreeMap<String, String> = [
            ("Lifecycle", "---- MODULE Lifecycle ----\nEXTENDS Naturals, FiniteSets\n===="),
            ("LifecycleMC", "---- MODULE LifecycleMC ----\nEXTENDS Lifecycle\n===="),
            ("ServerLifecycle", "---- MODULE ServerLifecycle ----\nEXTENDS Naturals\n===="),
            ("ServerLifecycleMC", "EXTENDS ServerLifecycle"),
            ("Drain", "EXTENDS Naturals\nLife == INSTANCE ServerLifecycle WITH x <- y"),
            ("DrainMC", "EXTENDS Drain, TLC"),
            ("Moves", "EXTENDS Naturals,\n        Lifecycle,\n  Drain\nVARIABLE Lifecycle2"),
        ]
        .into_iter()
        .map(|(m, t)| (m.to_owned(), t.to_owned()))
        .collect();
        uses(&sources)
    }

    #[test]
    fn names_the_modules_a_change_under_the_specs_touches() {
        let changed =
            files(&["specs/tla/CloudLimit.tla", "specs/tla/CloudLimitMC.must-fail-stale.cfg", "x.rs"]);
        assert_eq!(Specs::of(&changed), Specs::Touching(set(&["CloudLimit", "CloudLimitMC"])));
        assert_eq!(Specs::of(&files(&["specs/README.md", "Cargo.lock"])), Specs::Skip);
        assert_eq!(Specs::of(&files(&["specs/tla/CloudLimit.md"])), Specs::Skip, "TLC reads no words");
    }

    #[test]
    fn reads_what_each_module_extends_or_instantiates_among_the_specs() {
        let uses = graph();
        assert_eq!(uses["LifecycleMC"], set(&["Lifecycle"]));
        assert_eq!(uses["Lifecycle"], set(&[]), "the standard modules are not specs");
        assert_eq!(uses["Drain"], set(&["ServerLifecycle"]));
        assert_eq!(uses["Moves"], set(&["Lifecycle", "Drain"]), "a list over several lines");
    }

    #[test]
    fn checks_every_model_that_reaches_a_changed_module_and_no_other() {
        let uses = graph();
        assert_eq!(models_touching(&uses, &set(&["Lifecycle"])), ["LifecycleMC"]);
        assert_eq!(models_touching(&uses, &set(&["LifecycleMC"])), ["LifecycleMC"], "a config of its own");
        assert_eq!(
            models_touching(&uses, &set(&["ServerLifecycle"])),
            ["DrainMC", "ServerLifecycleMC"],
            "through an instance too"
        );
        assert!(models_touching(&uses, &set(&["Gone"])).is_empty(), "a spec removed with its model");
    }
}
