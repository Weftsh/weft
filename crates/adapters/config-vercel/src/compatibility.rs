//! Classifies a `vercel.json` the same way a deploy would: runs `apply()` for every key, then
//! reports supported / mapped / warned / unsupported paths (never values) for the weft.sh tool.

#[path = "compatibility_catalog.rs"]
mod compatibility_catalog;
#[path = "notes.rs"]
mod notes;

use serde::Serialize;
use serde_json::Value;
use weft_domain::{ConfigKind, DeploySpec};

use self::compatibility_catalog::{catalog, walk_build, walk_functions, walk_git, walk_images};
pub use self::notes::{FeatureNote, MOST_NOTES};
use self::notes::{Notes, note};
use super::apply;

/// Overall grade for a vercel.json against Weft.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum CompatibilityGrade {
    A,
    B,
    C,
    D,
    F,
}

/// What `POST /api/tools/vercel-json-check` answers for one document.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CompatibilityReport {
    pub supported: Vec<FeatureNote>,
    pub mapped: Vec<FeatureNote>,
    pub warnings: Vec<FeatureNote>,
    pub unsupported: Vec<FeatureNote>,
    pub fatal: Option<FeatureNote>,
    pub grade: CompatibilityGrade,
    pub summary: String,
    pub counts: CompatibilityCounts,
}

/// Counts mirrored in the JSON for agents that do not want to walk the lists, and for what a list leaves out.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CompatibilityCounts {
    pub supported: usize,
    pub mapped: usize,
    pub warnings: usize,
    pub unsupported: usize,
}

fn grade_of(fatal: bool, counts: &CompatibilityCounts) -> CompatibilityGrade {
    if fatal {
        return CompatibilityGrade::F;
    }
    match (counts.unsupported, counts.warnings) {
        (0, 0) => CompatibilityGrade::A,
        (0, _) => CompatibilityGrade::B,
        (unsupported, _) if unsupported <= counts.supported + counts.mapped => CompatibilityGrade::C,
        _ => CompatibilityGrade::D,
    }
}

fn summary_of(
    grade: CompatibilityGrade,
    fatal: Option<&FeatureNote>,
    counts: &CompatibilityCounts,
) -> String {
    if let Some(fatal) = fatal {
        return format!("Not compatible: `{}` stops a Weft deploy. {}", fatal.path, fatal.message);
    }
    let mut bits = Vec::new();
    if counts.supported > 0 {
        bits.push(format!("{} supported", counts.supported));
    }
    if counts.mapped > 0 {
        bits.push(format!("{} mapped to Weft equivalents", counts.mapped));
    }
    if counts.warnings > 0 {
        let s = if counts.warnings == 1 { "" } else { "s" };
        bits.push(format!("{} warning{s}", counts.warnings));
    }
    if counts.unsupported > 0 {
        bits.push(format!("{} unsupported", counts.unsupported));
    }
    let detail = if bits.is_empty() { "empty vercel.json".to_owned() } else { bits.join(", ") };
    match grade {
        CompatibilityGrade::A => format!("Fully compatible ({detail})."),
        CompatibilityGrade::B => format!("Compatible with notes ({detail})."),
        CompatibilityGrade::C => format!("Mostly compatible; some keys Weft ignores ({detail})."),
        CompatibilityGrade::D => {
            format!("Limited compatibility; many keys Weft does not apply ({detail}).")
        }
        CompatibilityGrade::F => format!("Not compatible ({detail})."),
    }
}

/// Classify a vercel.json object. Paths and messages only — never values from `env`, `build.env`,
/// domains, URLs, or other potentially sensitive fields. Uses the real `apply()` path so a key the
/// deploy would refuse or warn about is reported the same way.
pub fn analyze(document: &Value) -> CompatibilityReport {
    let catalog = catalog();
    let mut supported = Notes::default();
    let mut mapped = Notes::default();
    let mut warnings = Notes::default();
    let mut unsupported = Notes::default();
    let mut fatal = None;

    let Some(keys) = document.as_object() else {
        return finish(supported, mapped, warnings, unsupported, fatal);
    };

    // Drive the real parser once so malformed values and nested warnings match a deploy.
    let mut spec = DeploySpec::empty(ConfigKind::Vercel);
    for (key, value) in keys {
        if catalog.silent.contains(key) {
            continue;
        }
        if let Some(message) = catalog.fatal.get(key) {
            fatal = Some(note(&[key], message, None));
            continue;
        }
        // `apply` returns Err on malformation; keep going so the rest of the document is still graded.
        let _ = apply(&mut spec, key, value);
    }

    for (key, value) in keys {
        if catalog.silent.contains(key) {
            continue;
        }
        if catalog.fatal.contains_key(key) {
            continue;
        }
        if let Some(m) = catalog.mapped.get(key) {
            mapped.add(&[key], &m.message, Some(&m.weft));
            continue;
        }
        if !catalog.supported.contains(key) {
            unsupported.add(&[key], "not supported by Weft; ignored", None);
            continue;
        }
        match key.as_str() {
            "functions" => {
                supported.add(&[key], "applied as Vercel documents it", None);
                walk_functions(&catalog, value, &mut supported, &mut mapped, &mut unsupported);
            }
            "images" => {
                supported.add(&[key], "applied as Vercel documents it", None);
                walk_images(&catalog, value, &mut supported, &mut unsupported);
            }
            "git" => {
                supported.add(&[key], "applied as Vercel documents it", None);
                walk_git(&catalog, value, &mut supported, &mut unsupported);
            }
            "build" => {
                supported.add(&[key], "applied as Vercel documents it", None);
                walk_build(&catalog, value, &mut supported, &mut unsupported);
            }
            "env" => {
                supported.add(&[key], "applied as runtime variables (values are never reported)", None);
            }
            "relatedProjects" => {
                supported.add(&[key], "applied as Vercel documents it", None);
                if let Some(w) = spec.warnings.iter().find(|w| w.key == *key) {
                    warnings.add(&[key], &w.message, None);
                }
            }
            _ => {
                supported.add(&[key], "applied as Vercel documents it", None);
            }
        }
    }

    finish(supported, mapped, warnings, unsupported, fatal)
}

fn finish(
    supported: Notes,
    mapped: Notes,
    warnings: Notes,
    unsupported: Notes,
    fatal: Option<FeatureNote>,
) -> CompatibilityReport {
    let counts = CompatibilityCounts {
        supported: supported.count,
        mapped: mapped.count,
        warnings: warnings.count,
        unsupported: unsupported.count,
    };
    let grade = grade_of(fatal.is_some(), &counts);
    CompatibilityReport {
        summary: summary_of(grade, fatal.as_ref(), &counts),
        counts,
        supported: supported.listed(),
        mapped: mapped.listed(),
        warnings: warnings.listed(),
        unsupported: unsupported.listed(),
        fatal,
        grade,
    }
}

#[cfg(test)]
#[path = "compatibility_tests.rs"]
mod tests;
