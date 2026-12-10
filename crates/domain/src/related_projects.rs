//! Vercel's Related Projects (decision 0167): a deploy file names up to three other projects (`relatedProjects`: on
//! Vercel, of its own repository; on Weft, any of its team's with a public address), and the deploy is told where each
//! is reached in `VERCEL_RELATED_PROJECTS`, which `@vercel/related-projects` reads: a preview takes the same branch's
//! preview of each where it has one, production its production, and otherwise the `defaultHost` the app passes.

use std::fmt::Write as _;

use serde::{Deserialize, Serialize};

/// The most projects a deploy file may name, as Vercel allows.
pub const MOST_RELATED: usize = 3;

/// A project a deploy may name as related: another project of its team, and where it is reached now. A private
/// project is never one: it has no HTTPS name to give (decision 0167).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RelatedProject {
    /// Weft's id for it.
    pub id: String,
    pub name: String,
    /// The id of the Vercel project it was imported from, which a `vercel.json` written for Vercel names it by.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub imported_from: Option<String>,
    /// Production's address: the shortest of its custom domains, or its name on the platform's domain.
    pub production: String,
    /// The address of its preview of the deploy's branch, where that preview is ready; none for production's deploy.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preview: Option<String>,
}

impl RelatedProject {
    /// Whether a deploy file's entry names it: by Weft's id, its name, or the Vercel id it was imported from.
    pub fn named_by(&self, entry: &str) -> bool {
        entry == self.id || entry == self.name || self.imported_from.as_deref() == Some(entry)
    }
}

/// What a deploy whose file names `named` is told of the projects it may name, `known`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Related {
    /// `VERCEL_RELATED_PROJECTS`: each named project found, in the order named, as Vercel writes it.
    pub var: String,
    /// The entries that name no project in `known`, which the build's log says.
    pub unknown: Vec<String>,
}

/// What `named` (a deploy file's `relatedProjects`, of which the first [`MOST_RELATED`] count) finds in `known`: none
/// where it names nothing. A project named twice is given once. Weft gives no address to one deployment alone, so
/// production is given by its `alias` and never its `url`, which `@vercel/related-projects` reads only after it.
pub fn related_projects(named: &[String], known: &[RelatedProject]) -> Option<Related> {
    if named.is_empty() {
        return None;
    }
    let mut found: Vec<&RelatedProject> = Vec::new();
    let mut unknown = Vec::new();
    for entry in named.iter().take(MOST_RELATED) {
        match known.iter().find(|project| project.named_by(entry)) {
            Some(project) if !found.iter().any(|seen| seen.id == project.id) => found.push(project),
            Some(_) => {}
            None => unknown.push(entry.clone()),
        }
    }
    let projects: Vec<String> = found.into_iter().map(entry).collect();
    Some(Related { var: format!("[{}]", projects.join(",")), unknown })
}

/// One project as `VERCEL_RELATED_PROJECTS` holds it,
/// `{"project":{"id","name"},"production":{"alias"},"preview":{"branch"}}`, `preview` empty where it has none.
fn entry(project: &RelatedProject) -> String {
    let preview =
        project.preview.as_deref().map_or_else(String::new, |host| format!("\"branch\":{}", quoted(host)));
    format!(
        "{{\"project\":{{\"id\":{},\"name\":{}}},\"production\":{{\"alias\":{}}},\"preview\":{{{preview}}}}}",
        quoted(&project.id),
        quoted(&project.name),
        quoted(&project.production),
    )
}

/// `text` as a JSON string: quoted, with a quote, a backslash and every control character escaped.
fn quoted(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 2);
    out.push('"');
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            c if u32::from(c) < 0x20 => {
                let _ = write!(out, "\\u{:04x}", u32::from(c));
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

#[cfg(test)]
#[path = "related_projects_tests.rs"]
mod tests;
