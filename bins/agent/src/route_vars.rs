//! The variables a revision's routes list (decision 0154), kept beside its build for the router, which fills them
//! where those routes send a request: only the names the routes list, of what its running app is given, readable by
//! the agent's user alone, as `<revision>.env.json` is. It is written before `<revision>.deploy.json`, which the router
//! reads first, so the router never compiles the revision's routes without it. Its values are never logged.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use weft_domain::DeploySpec;

/// Keeps what `spec`'s routes list of what the app is given: the project's `env`, with `vercel`'s beneath it.
pub(crate) fn keep(
    data_dir: &Path,
    project: &str,
    revision: &str,
    spec: &DeploySpec,
    env: &BTreeMap<String, String>,
    vercel: &[(String, String)],
) -> Result<(), String> {
    let mut given = env.clone();
    for (key, value) in vercel {
        given.entry(key.clone()).or_insert_with(|| value.clone());
    }
    let listed = spec.route_env(&given);
    let path = file(data_dir, project, revision);
    let temp = path.with_extension("json.tmp");
    let written = serde_json::to_vec(&listed).map_err(std::io::Error::other).and_then(|json| {
        let mut options = std::fs::OpenOptions::new();
        options.write(true).create(true).truncate(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        std::io::Write::write_all(&mut options.open(&temp)?, &json)?;
        std::fs::rename(&temp, &path)
    });
    written.map_err(|e| format!("cannot keep the variables its routes fill: {e}"))
}

fn file(data_dir: &Path, project: &str, revision: &str) -> PathBuf {
    data_dir.join("builds").join(project).join(format!("{revision}.route-env.json"))
}

#[cfg(test)]
#[path = "route_vars_tests.rs"]
mod tests;
