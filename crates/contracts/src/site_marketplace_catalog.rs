//! Canonical marketplace catalog JSON for `web/site` (decision 0208): generated from
//! `weft_domain::marketplace::catalog()`, held by a test so `/marketplace` cannot drift from the
//! domain. `WEFT_WRITE=1 cargo nextest run -p weft-contracts site_marketplace` rewrites the file.

use serde::Serialize;
use serde_json::json;
use weft_domain::marketplace::{ServiceTemplate, TemplateStatus, catalog};

/// Path of the held file, relative to the repository root.
pub const SITE_CATALOG_PATH: &str = "web/site/src/data/marketplace-catalog.json";

#[derive(Debug, Clone, Serialize)]
struct Export {
    name: String,
    summary: String,
}

#[derive(Debug, Clone, Serialize)]
struct Config {
    key: String,
    summary: String,
    required: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    default: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
struct Backup {
    byo_s3: bool,
    scheduled: bool,
    restore: bool,
}

#[derive(Debug, Clone, Serialize)]
struct App {
    id: String,
    name: String,
    summary: String,
    category: String,
    category_label: String,
    status: String,
    status_label: String,
    recommended: bool,
    exports: Vec<Export>,
    config: Vec<Config>,
    backup: Backup,
    highlights: Vec<String>,
    /// The memory a server must have free for it, as its template has it; none while there is nothing to run.
    #[serde(skip_serializing_if = "Option::is_none")]
    memory_mb: Option<u64>,
    /// CLI provision line for Available templates; empty for Coming Soon.
    provision: String,
}

/// The catalog as Astro reads it: every domain entry, in catalog order, with labels and highlights.
pub fn document() -> serde_json::Value {
    let apps: Vec<App> = catalog().iter().map(app).collect();
    json!({ "apps": apps })
}

/// Pretty JSON ending in a newline, as the held file must be.
pub fn written() -> String {
    let mut text = serde_json::to_string_pretty(&document()).unwrap_or_default();
    text.push('\n');
    text
}

fn app(template: &ServiceTemplate) -> App {
    let exports: Vec<Export> = template
        .exports
        .iter()
        .map(|e| Export { name: e.name.to_owned(), summary: e.summary.to_owned() })
        .collect();
    let config: Vec<Config> = template
        .config
        .iter()
        .map(|c| Config {
            key: c.key.to_owned(),
            summary: c.summary.to_owned(),
            required: c.required,
            default: c.default.map(str::to_owned),
        })
        .collect();
    let backup = Backup {
        byo_s3: template.backup.byo_s3,
        scheduled: template.backup.scheduled,
        restore: template.backup.restore,
    };
    let status = template.status.as_str().to_owned();
    let (status_label, provision) = match template.status {
        TemplateStatus::Available => {
            ("Available".to_owned(), format!("weft marketplace provision {} <name>", template.id))
        }
        TemplateStatus::ComingSoon => ("Coming soon".to_owned(), String::new()),
    };
    App {
        id: template.id.to_string(),
        name: template.name.to_owned(),
        summary: template.summary.to_owned(),
        category: template.category.as_str().to_owned(),
        category_label: template.category.label().to_owned(),
        status,
        status_label,
        recommended: template.recommended,
        highlights: highlights(&exports, &backup),
        exports,
        config,
        backup,
        memory_mb: template.runtime.as_ref().map(|runtime| runtime.limits.memory_mb),
        provision,
    }
}

fn highlights(exports: &[Export], backup: &Backup) -> Vec<String> {
    let mut out = Vec::new();
    if backup.byo_s3 && backup.restore {
        out.push("BYO-S3 backup & one-click restore".to_owned());
    }
    if backup.scheduled {
        out.push("Scheduled backups to your bucket".to_owned());
    }
    for export in exports {
        out.push(format!("Auto-wires {}", export.name));
    }
    out
}

#[cfg(test)]
#[path = "site_marketplace_catalog_tests.rs"]
mod tests;
