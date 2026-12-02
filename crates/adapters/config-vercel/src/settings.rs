//! `crons`, `functions`, `images`, `git` and the legacy `env` keys.

use std::time::Duration;

use serde_json::Value;
use weft_domain::{Cron, CronSchedule, DeploySpec, FunctionRule, ImageSettings};
use weft_ports::ConfigError;

use crate::json::{FILE, array, boolean, invalid, number, object, required_string, string_map, strings};

pub(crate) fn crons(value: &Value) -> Result<Vec<Cron>, ConfigError> {
    array("crons", value)?
        .iter()
        .enumerate()
        .map(|(i, item)| {
            let key = format!("crons[{i}]");
            let job = object(&key, item)?;
            let path = required_string(&format!("{key}.path"), job.get("path"))?;
            if !path.starts_with('/') {
                return Err(invalid(&format!("{key}.path"), "must start with `/`"));
            }
            let schedule = required_string(&format!("{key}.schedule"), job.get("schedule"))?;
            // A schedule that would never run as written stops the deploy, as it does on Vercel.
            let parsed = CronSchedule::parse(&schedule)
                .map_err(|error| invalid(&format!("{key}.schedule"), &error.to_string()))?;
            Ok(Cron { path, schedule: parsed.to_string() })
        })
        .collect()
}

/// `maxDuration` becomes the function timeout; `memory` is ignored with a warning (autoscaling decides).
pub(crate) fn functions(spec: &mut DeploySpec, value: &Value) -> Result<(), ConfigError> {
    for (pattern, settings) in object("functions", value)? {
        let key = format!("functions.{pattern}");
        let mut timeout = None;
        for (name, setting) in object(&key, settings)? {
            let at = format!("{key}.{name}");
            match name.as_str() {
                "maxDuration" => timeout = Some(Duration::from_secs(number(&at, setting)?)),
                "memory" => spec.warn(FILE, &at, "ignored: autoscaling decides memory"),
                _ => spec.warn(FILE, &at, "not supported by Weft; ignored"),
            }
        }
        spec.functions.push(FunctionRule { pattern: pattern.clone(), timeout });
    }
    Ok(())
}

pub(crate) fn images(spec: &mut DeploySpec, value: &Value) -> Result<(), ConfigError> {
    let mut images = ImageSettings::default();
    for (name, setting) in object("images", value)? {
        let at = format!("images.{name}");
        match name.as_str() {
            "sizes" => {
                images.sizes = array(&at, setting)?
                    .iter()
                    .map(|size| number(&at, size).map(|n| u32::try_from(n).unwrap_or(u32::MAX)))
                    .collect::<Result<_, _>>()?;
            }
            "formats" => images.formats = strings(&at, setting)?,
            "domains" => images.remote_hosts.extend(strings(&at, setting)?),
            "remotePatterns" => {
                for (i, pattern) in array(&at, setting)?.iter().enumerate() {
                    let entry = format!("{at}[{i}]");
                    let host = required_string(
                        &format!("{entry}.hostname"),
                        object(&entry, pattern)?.get("hostname"),
                    )?;
                    images.remote_hosts.push(host);
                }
            }
            "minimumCacheTTL" => images.minimum_cache_ttl = Some(Duration::from_secs(number(&at, setting)?)),
            _ => spec.warn(FILE, &at, "not supported by Weft; ignored"),
        }
    }
    spec.images = Some(images);
    Ok(())
}

/// `git.deploymentEnabled`: `false` for every branch, or an object of branch (or glob) to on/off.
pub(crate) fn git(spec: &mut DeploySpec, value: &Value) -> Result<(), ConfigError> {
    for (name, setting) in object("git", value)? {
        let at = format!("git.{name}");
        if name != "deploymentEnabled" {
            spec.warn(FILE, &at, "not supported by Weft; ignored");
            continue;
        }
        match setting {
            Value::Bool(enabled) => spec.branches.deployments_enabled = *enabled,
            Value::Object(branches) => {
                for (branch, enabled) in branches {
                    let enabled = boolean(&format!("{at}.{branch}"), enabled)?;
                    spec.branches.per_branch.insert(branch.clone(), enabled);
                }
            }
            _ => return Err(invalid(&at, "must be true, false or an object of branches")),
        }
    }
    Ok(())
}

/// `build.env` and the legacy top-level `env`: honoured, below the project's own environment variables.
pub(crate) fn build(spec: &mut DeploySpec, value: &Value) -> Result<(), ConfigError> {
    for (name, setting) in object("build", value)? {
        if name == "env" {
            spec.build.env.extend(string_map("build.env", setting)?);
        } else {
            spec.warn(FILE, &format!("build.{name}"), "not supported by Weft; ignored");
        }
    }
    Ok(())
}

pub(crate) fn env(spec: &mut DeploySpec, value: &Value) -> Result<(), ConfigError> {
    spec.build.env.extend(string_map("env", value)?);
    Ok(())
}
