//! `vercel.json`, read key by key into a `DeploySpec` (PRD, "Vercel config compatibility"), and platform.json,
//! Weft's own file, which says the same keys the same way (decision 0061).
//!
//! A repo that deploys on Vercel should deploy on Weft with no edits. Every key below is honoured as Vercel
//! documents it; keys Weft does not apply become warnings that name them, and the deploy continues. A key
//! that is present but malformed stops the deploy with the key's path, as Vercel's validation would.

mod build_output;
mod compatibility;
mod conditions;
mod json;
mod platform;
mod prerender;
mod route_env;
mod routes;
mod schema;
mod settings;
mod transforms;

use serde_json::Value;
use weft_domain::{ConfigKind, DeploySpec, OutputDirectory, bun_major};
use weft_ports::{ConfigError, ConfigSource, RepoFiles};

pub use crate::build_output::{BuildOutputApi, FUNCTION_HOST, FUNCTION_LIMITS};
pub use crate::compatibility::{CompatibilityGrade, CompatibilityReport, FeatureNote, MOST_NOTES, analyze};
use crate::json::{FILE, boolean, invalid, string};
pub use crate::platform::PlatformJson;

/// The `vercel.json` adapter.
#[derive(Debug, Clone, Copy, Default)]
pub struct VercelJson;

impl ConfigSource for VercelJson {
    fn kind(&self) -> ConfigKind {
        ConfigKind::Vercel
    }

    fn load(&self, files: &dyn RepoFiles) -> Result<Option<DeploySpec>, ConfigError> {
        let Some(bytes) = files.read(FILE) else { return Ok(None) };
        let document: Value = serde_json::from_slice(&bytes).map_err(|error| ConfigError::Invalid {
            file: FILE.to_owned(),
            message: format!("is not valid JSON: {error}"),
        })?;
        let keys = document.as_object().ok_or_else(|| invalid("(top level)", "must be an object"))?;
        if let Some(services) = keys.get("services") {
            return Err(services_later(services));
        }
        let mut spec = DeploySpec::empty(ConfigKind::Vercel);
        for (key, value) in keys {
            apply(&mut spec, key, value)?;
        }
        Ok(Some(spec))
    }
}

pub(crate) fn apply(spec: &mut DeploySpec, key: &str, value: &Value) -> Result<(), ConfigError> {
    let build = &mut spec.build;
    match key {
        "buildCommand" => build.build_command = string(key, value)?,
        "installCommand" => build.install_command = string(key, value)?,
        "outputDirectory" => {
            let read = string(key, value)?.map(|folder| OutputDirectory::parse(&folder)).transpose();
            build.output_directory = read.map_err(|error| invalid(key, &error.to_string()))?;
        }
        "devCommand" => build.dev_command = string(key, value)?,
        // `null` is Vercel's "Other": no framework preset.
        "framework" => build.framework = Some(string(key, value)?.unwrap_or_else(|| "other".to_owned())),
        "rewrites" => {
            spec.rewrites = routes::rewrites(value)?;
            routes::rewrites_said(spec, FILE);
            route_env::rules_said(spec, FILE);
        }
        "redirects" => {
            spec.redirects = routes::redirects(value)?;
            route_env::rules_said(spec, FILE);
        }
        "headers" => spec.headers = routes::headers(value)?,
        "cleanUrls" => spec.url_style.clean_urls = boolean(key, value)?,
        "trailingSlash" => spec.url_style.trailing_slash = Some(boolean(key, value)?),
        "crons" => spec.crons = settings::crons(value, false)?,
        "functions" => settings::functions(spec, value, false)?,
        "images" => settings::images(spec, value)?,
        "git" => settings::git(spec, value)?,
        "ignoreCommand" => spec.branches.ignore_command = string(key, value)?,
        "bunVersion" => build.bun = bun_version(key, value)?,
        "build" => settings::build(spec, value)?,
        "env" => settings::env(spec, value)?,
        "relatedProjects" => settings::related_projects(spec, value)?,
        "regions" | "functionFailoverRegions" => {
            spec.warn(FILE, key, "ignored: autoscaling decides placement");
        }
        // Editor metadata: carries no deploy behaviour.
        "$schema" => {}
        _ => spec.warn(FILE, key, "not supported by Weft; ignored"),
    }
    Ok(())
}

/// `services`: several services from one repository, each with its own folder, framework or entrypoint, and rewrites
/// that send paths to them (`"destination": {"service": "backend"}`). The PRD leaves several services from one
/// repository until after Weft's first version; such a project has no app at its top, so its deploy stops and says
/// what does deploy now: each service as a project of its own.
fn services_later(value: &Value) -> ConfigError {
    let names = value.as_object().map(|services| services.keys().cloned().collect::<Vec<_>>().join(", "));
    let named =
        names.filter(|names| !names.is_empty()).map(|names| format!(" ({names})")).unwrap_or_default();
    invalid(
        "services",
        &format!(
            "names several services{named}, which Weft does not deploy from one repository yet. Deploy each service \
             as a project of its own, with its `root` as the project's root directory"
        ),
    )
}

/// `bunVersion`: the Bun the app runs on (decision 0134), a range that allows Bun 1 (`1.x`), as Vercel reads it.
fn bun_version(key: &str, value: &Value) -> Result<Option<u64>, ConfigError> {
    let Some(text) = string(key, value)? else { return Ok(None) };
    bun_major(&text)
        .map(Some)
        .map_err(|error| invalid(key, &format!("must name a Bun Weft runs, as `1.x` does: {error}")))
}

#[cfg(test)]
#[path = "tests.rs"]
mod tests;

#[cfg(test)]
#[path = "catalog_tests.rs"]
mod catalog_tests;
