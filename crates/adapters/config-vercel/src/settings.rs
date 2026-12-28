//! `crons`, `functions`, `images`, `git`, `build`, `env` and `relatedProjects`.

use std::time::Duration;

use serde_json::Value;
use weft_domain::{
    Cron, CronSchedule, CronTask, DeploySpec, FunctionRule, ImageSettings, MOST_RELATED, RemotePattern,
    shown_name,
};
use weft_ports::ConfigError;

use crate::json::{FILE, array, boolean, invalid, number, object, required_string, string_map, strings};

/// `crons`, as Vercel reads them: each a path called with GET, and its schedule. With `commands`, as platform.json
/// reads them (decision 0095): a `command` in place of a `path`, never both.
pub(crate) fn crons(value: &Value, commands: bool) -> Result<Vec<Cron>, ConfigError> {
    array("crons", value)?
        .iter()
        .enumerate()
        .map(|(i, item)| {
            let key = format!("crons[{i}]");
            let job = object(&key, item)?;
            let task = match (job.get("path"), job.get("command").filter(|_| commands)) {
                (Some(_), Some(_)) => {
                    return Err(invalid(&key, "has both `path` and `command`: give it one"));
                }
                (None, None) if commands => return Err(invalid(&key, "needs a `path` or a `command`")),
                (None, Some(command)) => {
                    let command = required_string(&format!("{key}.command"), Some(command))?;
                    if command.trim().is_empty() {
                        return Err(invalid(&format!("{key}.command"), "must not be empty"));
                    }
                    CronTask::Command(command.trim().to_owned())
                }
                (path, _) => {
                    let path = required_string(&format!("{key}.path"), path)?;
                    if !path.starts_with('/') {
                        return Err(invalid(&format!("{key}.path"), "must start with `/`"));
                    }
                    CronTask::Path(path)
                }
            };
            let schedule = required_string(&format!("{key}.schedule"), job.get("schedule"))?;
            // A schedule that would never run as written stops the deploy, as it does on Vercel.
            let parsed = CronSchedule::parse(&schedule)
                .map_err(|error| invalid(&format!("{key}.schedule"), &error.to_string()))?;
            Ok(Cron { task, schedule: parsed.to_string() })
        })
        .collect()
}

/// `maxDuration` becomes the function timeout, and `supportsCancellation` stops it as its visitor leaves; `memory` is
/// ignored with a warning: an app's is a project setting (decision 0257). With `ours`, as platform.json reads them: `maxBodySize` too, in MB, which
/// Vercel has no key for and stops a deploy at.
pub(crate) fn functions(spec: &mut DeploySpec, value: &Value, ours: bool) -> Result<(), ConfigError> {
    for (pattern, settings) in object("functions", value)? {
        // Shown to a length before each of its settings is named by it: a file may give one pattern thousands.
        let key = format!("functions.{}", shown_name(pattern));
        let mut rule = FunctionRule { pattern: pattern.clone(), ..FunctionRule::default() };
        for (name, setting) in object(&key, settings)? {
            let at = format!("{key}.{name}");
            match name.as_str() {
                "maxDuration" => rule.timeout = Some(Duration::from_secs(number(&at, setting)?)),
                "supportsCancellation" => rule.cancels = Some(boolean(&at, setting)?),
                "maxBodySize" if ours => {
                    rule.most_body = Some(number(&at, setting)?.saturating_mul(1024 * 1024));
                }
                "maxBodySize" => spec.warn(FILE, &at, "ignored: Weft reads it in platform.json alone"),
                "memory" => spec.warn(
                    FILE,
                    &at,
                    "ignored: an app's memory is a project setting (`weft projects update --memory-production`)",
                ),
                _ => spec.warn(FILE, &at, "not supported by Weft; ignored"),
            }
        }
        spec.functions.push(rule);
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
            "domains" => {
                images.remote.extend(strings(&at, setting)?.iter().map(|host| RemotePattern::domain(host)));
            }
            "remotePatterns" => {
                for (i, pattern) in array(&at, setting)?.iter().enumerate() {
                    images.remote.push(remote_pattern(spec, &format!("{at}[{i}]"), pattern)?);
                }
            }
            "minimumCacheTTL" => images.minimum_cache_ttl = Some(Duration::from_secs(number(&at, setting)?)),
            _ => spec.warn(FILE, &at, "not supported by Weft; ignored"),
        }
    }
    spec.images = Some(images);
    Ok(())
}

/// The longest pattern of a host or a path Vercel takes: each image request is matched against it.
const LONGEST_PATTERN: usize = 256;

/// One of `images.remotePatterns`: its host is required, and a protocol other than http or https refused.
fn remote_pattern(spec: &mut DeploySpec, at: &str, value: &Value) -> Result<RemotePattern, ConfigError> {
    let entry = object(at, value)?;
    let text = |key: &str| entry.get(key).and_then(Value::as_str).map(str::to_owned);
    let hostname = required_string(&format!("{at}.hostname"), entry.get("hostname"))?;
    let protocol = text("protocol");
    if protocol.as_deref().is_some_and(|p| !["http", "https"].contains(&p.trim_end_matches(':'))) {
        return Err(invalid(&format!("{at}.protocol"), "must be http or https"));
    }
    for (key, value) in [("hostname", Some(&hostname)), ("pathname", text("pathname").as_ref())] {
        if value.is_some_and(|pattern| pattern.chars().count() > LONGEST_PATTERN) {
            let message = format!("must be at most {LONGEST_PATTERN} characters, as on Vercel");
            return Err(invalid(&format!("{at}.{key}"), &message));
        }
    }
    for key in
        entry.keys().filter(|k| !["protocol", "hostname", "port", "pathname", "search"].contains(&k.as_str()))
    {
        spec.warn(FILE, &format!("{at}.{key}"), "not supported by Weft; ignored");
    }
    Ok(RemotePattern {
        protocol,
        hostname,
        port: text("port"),
        pathname: text("pathname"),
        search: text("search"),
    })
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

/// `build.env`: the build's, below the project's own environment variables, and never the running app's (decision 0144).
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

/// The top-level `env`: the running app's, as Vercel gives it to the deployment's functions, below the project's own
/// environment variables, and never the build's (decision 0144).
pub(crate) fn env(spec: &mut DeploySpec, value: &Value) -> Result<(), ConfigError> {
    spec.env.extend(string_map("env", value)?);
    Ok(())
}

/// `relatedProjects`: the other projects of this repository its deploys are told where to reach (decision 0167), by
/// Weft's id, name, or the Vercel id a project was imported from; past Vercel's three, the rest are left, and said.
pub(crate) fn related_projects(spec: &mut DeploySpec, value: &Value) -> Result<(), ConfigError> {
    let mut named = strings("relatedProjects", value)?;
    if named.len() > MOST_RELATED {
        let left = named.split_off(MOST_RELATED).join(", ");
        let message = format!("names more than Vercel's {MOST_RELATED}: {left} not told to the deploy");
        spec.warn(FILE, "relatedProjects", &message);
    }
    spec.related_projects = named;
    Ok(())
}
