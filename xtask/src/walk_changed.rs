//! Which areas of the walk a change reaches, for `tools/walk.sh changed`: those that cover a file it changes, by what
//! each says at its own top (`walk_areas.rs`), and the core ones for what may ship and none covers. The crates that
//! depend on a changed one are not asked: from `weft-domain` they are every program, and every area.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use crate::Result;
use crate::affected::{changed_files, owner};
use crate::metadata::{DepKind, Package, workspace_packages};
use crate::scenarios::git;
use crate::walk_areas::{Area, named, read_all};

/// Whose line `never="..."` names what at the root never reaches a program or a screen, which `cargo xtask check` holds
/// to the code (decision 0237).
const WALKED: &str = "tools/walk/walked.sh";
/// What every area starts, sends or is read with: a change there reaches the core areas, whatever names it too.
const COMMON: [&str; 3] = ["tools/walk.sh", "tools/walk/", "tools/e2e/"];
/// Of the walk, and none of what it does.
const RECORDED: &str = "tools/walk/recorded/";
/// In `web/`, and no part of the dashboard or weft.sh: what tests and lints them, and the package apps install.
const NOT_SCREENS: [&str; 6] = [
    "web/app-sdk/",
    "web/dashboard/scripts/",
    "web/eslint.config.mjs",
    "web/guardrails/",
    "web/.prettier",
    "web/unslop.config.json",
];

pub(crate) fn run(root: &Path, base: &str) -> Result {
    let walk = Walk::of(root)?;
    // Where the change began: what `main` got since is not the change's.
    let began = git(root, &["merge-base", base, "HEAD"])?;
    let files = changed_files(root, began.as_deref().map_or(base, str::trim))?;
    let (areas, said) = walk.asked(files.as_deref(), base);
    eprint!("{said}");
    areas.iter().for_each(|name| println!("{name}"));
    Ok(())
}

struct Walk {
    areas: Vec<Area>,
    /// The names at the root that never ship, one that begins with `*` by its ending.
    never: Vec<String>,
    packages: Vec<Package>,
    /// The crates the four programs are made of.
    shipped: BTreeSet<String>,
}

/// What a change reaches: each area with the files it is walked for.
#[derive(Debug, Default)]
struct Choice {
    areas: BTreeMap<String, BTreeSet<String>>,
    /// What the core areas are walked for: files that may ship and no area covers, and the walk's own.
    uncovered: Vec<String>,
    common: Vec<String>,
    core: Vec<String>,
    /// What no program or screen is made from.
    aside: Vec<String>,
}

impl Walk {
    fn of(root: &Path) -> Result<Self> {
        let script = std::fs::read_to_string(root.join(WALKED)).map_err(|why| format!("{WALKED}: {why}"))?;
        let never = script.lines().find_map(|line| line.strip_prefix("never=\"")?.strip_suffix('"'));
        let never = never.ok_or_else(|| format!("{WALKED} has no line `never=\"...\"`"))?;
        let packages = workspace_packages(root)?;
        Ok(Self {
            areas: read_all(root, &crate::scan::repo_files(root)?)?,
            never: never.split_whitespace().map(str::to_owned).collect(),
            shipped: shipped(&packages),
            packages,
        })
    }

    /// The areas to walk and what is said of them; with no files, where nothing tells what changed, all there are.
    fn asked(&self, files: Option<&[String]>, base: &str) -> (Vec<String>, String) {
        let Some(files) = files else {
            let all = self.areas.iter().map(|area| area.name.clone()).collect();
            return (
                all,
                format!("every area: this clone has no {base} to compare with (`git fetch origin main`)\n"),
            );
        };
        let choice = self.choose(files);
        let said = choice.told(base, self.areas.len());
        (choice.areas.into_keys().collect(), said)
    }

    fn choose(&self, files: &[String]) -> Choice {
        let mut choice = Choice::default();
        for file in files {
            let own = named(file).filter(|name| self.areas.iter().any(|area| area.name == *name));
            // A test is walked by no area but one that names that very file.
            let test = is_test(file);
            let covers = |area: &&Area| if test { area.covers.contains(file) } else { area.covers(file) };
            let covering: Vec<&str> = own
                .into_iter()
                .chain(self.areas.iter().filter(covers).map(|area| area.name.as_str()))
                .collect();
            for name in &covering {
                choice.areas.entry((*name).to_owned()).or_default().insert(file.clone());
            }
            let common = COMMON.iter().any(|path| file.starts_with(path)) && !file.starts_with(RECORDED);
            if common && own.is_none() && !test {
                choice.common.push(file.clone());
            } else if covering.is_empty() {
                let to = if self.may_ship(file) { &mut choice.uncovered } else { &mut choice.aside };
                to.push(file.clone());
            }
        }
        if !choice.uncovered.is_empty() || !choice.common.is_empty() {
            for area in self.areas.iter().filter(|area| area.core.is_some()) {
                choice.areas.entry(area.name.clone()).or_default();
                choice.core.push(area.name.clone());
            }
        }
        choice
    }

    /// Whether a program or a screen may be made from it: anything nobody named as never reaching one.
    fn may_ship(&self, file: &str) -> bool {
        let at_root = file.split('/').next().unwrap_or_default();
        let never = self
            .never
            .iter()
            .any(|name| name.strip_prefix('*').map_or(name == at_root, |end| at_root.ends_with(end)));
        let of_no_program = owner(file, &self.packages).is_some_and(|name| !self.shipped.contains(name));
        !(never || of_no_program || is_test(file) || NOT_SCREENS.iter().any(|path| file.starts_with(path)))
    }
}

/// The programs and every crate they are built with, tests' alone left out.
fn shipped(packages: &[Package]) -> BTreeSet<String> {
    let mut found = BTreeSet::new();
    let mut next: Vec<&Package> =
        packages.iter().filter(|package| package.dir.starts_with("bins/")).collect();
    while let Some(package) = next.pop() {
        if found.insert(package.name.clone()) {
            let needs =
                package.dependencies.iter().filter(|needs| needs.is_path && needs.kind != DepKind::Dev);
            next.extend(needs.filter_map(|needs| packages.iter().find(|package| package.name == needs.name)));
        }
    }
    found
}

fn is_test(file: &str) -> bool {
    let name = file.rsplit('/').next().unwrap_or_default();
    ["/tests/", "/snapshots/", "/proptest-regressions/"].iter().any(|folder| file.contains(folder))
        || ["_tests.", ".test.", "_conformance.rs", "playwright.config.ts"]
            .iter()
            .any(|part| name.contains(part))
        || ["tests.", "tests_"].iter().any(|start| name.starts_with(start))
}

impl Choice {
    /// What is said of it before it is walked.
    fn told(&self, base: &str, of: usize) -> String {
        let mut said = match self.areas.len() {
            0 => format!("no area of the walk: nothing changed since {base} is of a program or a screen\n"),
            some => format!("{some} of {of} areas of the walk, for what changed since {base}:\n"),
        };
        for (name, files) in self.areas.iter().filter(|(_, files)| !files.is_empty()) {
            said += &format!("  {name}: {}\n", some_of(files.iter()));
        }
        let core = self.core.join(" ");
        if !self.uncovered.is_empty() {
            // Every one by name: this is what nobody has said how to walk.
            said += &format!("  the core areas ({core}): no area covers {}\n", self.uncovered.join(", "));
        }
        if !self.common.is_empty() {
            said += &format!("  the core areas ({core}): every area uses {}\n", some_of(self.common.iter()));
        }
        if !self.aside.is_empty() {
            said +=
                &format!("  walked by none, being of no program or screen: {}\n", some_of(self.aside.iter()));
        }
        said
    }
}

fn some_of<'a>(files: impl ExactSizeIterator<Item = &'a String>) -> String {
    const SHOWN: usize = 4;
    let more = files.len().saturating_sub(SHOWN);
    let shown = files.take(SHOWN).map(String::as_str).collect::<Vec<_>>().join(", ");
    if more == 0 { shown } else { format!("{shown} and {more} more") }
}

#[cfg(test)]
#[path = "walk_changed_tests.rs"]
mod tests;
