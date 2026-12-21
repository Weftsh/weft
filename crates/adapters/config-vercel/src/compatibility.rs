//! Classifies a `vercel.json` the same way a deploy would: runs `apply()` for every key, then
//! reports supported / mapped / warned / unsupported paths (never values) for the weft.sh tool.

#[path = "compatibility_catalog.rs"]
mod compatibility_catalog;

use serde::Serialize;
use serde_json::Value;
use weft_domain::{ConfigKind, DeploySpec};

use self::compatibility_catalog::{catalog, walk_build, walk_functions, walk_git, walk_images};
use super::apply;

/// One feature path in a compatibility report. Paths only — never env values, domains, or URLs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FeatureNote {
    pub path: String,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub weft: Option<String>,
}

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

/// Counts mirrored in the JSON for agents that do not want to walk the lists.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CompatibilityCounts {
    pub supported: usize,
    pub mapped: usize,
    pub warnings: usize,
    pub unsupported: usize,
}

pub(super) fn note(path: impl Into<String>, message: impl Into<String>, weft: Option<String>) -> FeatureNote {
    FeatureNote { path: path.into(), message: message.into(), weft }
}

fn grade_of(
    fatal: &Option<FeatureNote>,
    supported: &[FeatureNote],
    mapped: &[FeatureNote],
    warnings: &[FeatureNote],
    unsupported: &[FeatureNote],
) -> CompatibilityGrade {
    if fatal.is_some() {
        return CompatibilityGrade::F;
    }
    let total = supported.len() + mapped.len() + warnings.len() + unsupported.len();
    if total == 0 || (unsupported.is_empty() && warnings.is_empty()) {
        return CompatibilityGrade::A;
    }
    if unsupported.is_empty() {
        return CompatibilityGrade::B;
    }
    if unsupported.len() <= supported.len() + mapped.len() {
        return CompatibilityGrade::C;
    }
    CompatibilityGrade::D
}

fn summary_of(
    grade: CompatibilityGrade,
    fatal: &Option<FeatureNote>,
    supported: &[FeatureNote],
    mapped: &[FeatureNote],
    warnings: &[FeatureNote],
    unsupported: &[FeatureNote],
) -> String {
    if let Some(fatal) = fatal {
        return format!("Not compatible: `{}` stops a Weft deploy. {}", fatal.path, fatal.message);
    }
    let mut bits = Vec::new();
    if !supported.is_empty() {
        bits.push(format!("{} supported", supported.len()));
    }
    if !mapped.is_empty() {
        bits.push(format!("{} mapped to Weft equivalents", mapped.len()));
    }
    if !warnings.is_empty() {
        let s = if warnings.len() == 1 { "" } else { "s" };
        bits.push(format!("{} warning{s}", warnings.len()));
    }
    if !unsupported.is_empty() {
        bits.push(format!("{} unsupported", unsupported.len()));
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
    let mut supported = Vec::new();
    let mut mapped = Vec::new();
    let mut warnings = Vec::new();
    let mut unsupported = Vec::new();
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
            fatal = Some(note(key.clone(), message.clone(), None));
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
            mapped.push(note(key.clone(), m.message.clone(), Some(m.weft.clone())));
            continue;
        }
        if !catalog.supported.contains(key) {
            unsupported.push(note(key.clone(), "not supported by Weft; ignored", None));
            continue;
        }
        match key.as_str() {
            "functions" => {
                supported.push(note(key.clone(), "applied as Vercel documents it", None));
                walk_functions(&catalog, value, &mut supported, &mut mapped, &mut unsupported);
            }
            "images" => {
                supported.push(note(key.clone(), "applied as Vercel documents it", None));
                walk_images(&catalog, value, &mut supported, &mut unsupported);
            }
            "git" => {
                supported.push(note(key.clone(), "applied as Vercel documents it", None));
                walk_git(&catalog, value, &mut supported, &mut unsupported);
            }
            "build" => {
                supported.push(note(key.clone(), "applied as Vercel documents it", None));
                walk_build(&catalog, value, &mut supported, &mut unsupported);
            }
            "env" => {
                supported.push(note(
                    key.clone(),
                    "applied as runtime variables (values are never reported)",
                    None,
                ));
            }
            "relatedProjects" => {
                supported.push(note(key.clone(), "applied as Vercel documents it", None));
                if let Some(w) = spec.warnings.iter().find(|w| w.key == *key) {
                    warnings.push(note(key.clone(), w.message.clone(), None));
                }
            }
            _ => {
                supported.push(note(key.clone(), "applied as Vercel documents it", None));
            }
        }
    }

    finish(supported, mapped, warnings, unsupported, fatal)
}

fn finish(
    supported: Vec<FeatureNote>,
    mapped: Vec<FeatureNote>,
    warnings: Vec<FeatureNote>,
    unsupported: Vec<FeatureNote>,
    fatal: Option<FeatureNote>,
) -> CompatibilityReport {
    let grade = grade_of(&fatal, &supported, &mapped, &warnings, &unsupported);
    let summary = summary_of(grade, &fatal, &supported, &mapped, &warnings, &unsupported);
    CompatibilityReport {
        counts: CompatibilityCounts {
            supported: supported.len(),
            mapped: mapped.len(),
            warnings: warnings.len(),
            unsupported: unsupported.len(),
        },
        supported,
        mapped,
        warnings,
        unsupported,
        fatal,
        grade,
        summary,
    }
}

#[cfg(test)]
#[path = "compatibility_tests.rs"]
mod tests;
