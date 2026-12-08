//! The functions in `api/` beside a framework's own server (decision 0137): Next.js, Nuxt, Nitro, SvelteKit and Astro
//! start with their own commands, so the agent has Node load the preload it wrote beside the build first
//! (`NODE_OPTIONS=--import`), and Bun likewise (`BUN_OPTIONS=--preload`), before any options of the app's own. A
//! start command that runs through a package manager (`npm run start`) hands both on to the server it starts.

use std::collections::BTreeMap;
use std::path::Path;

use weft_domain::{DeploySpec, FUNCTIONS_PRELOAD, Version};

/// Puts the preload in `env`, the web process's variables, when `spec` runs its functions in its framework's server
/// and `dir`, where it starts, holds the preload; or says why the functions cannot be loaded there.
pub(crate) fn add(spec: &DeploySpec, dir: &Path, env: &mut BTreeMap<String, String>) -> Result<(), String> {
    if !spec.preloads_functions() {
        return Ok(());
    }
    let preload = dir.join(FUNCTIONS_PRELOAD);
    if !preload.is_file() {
        return Err(format!("its build has no {FUNCTIONS_PRELOAD}, so the functions in api/ are not loaded"));
    }
    let node = spec.build.toolchain.map(|toolchain| toolchain.node);
    if let Some(node) = node.filter(|node| !takes_import(*node)) {
        return Err(format!(
            "Node {node} cannot load the functions in api/ beside its server: that takes Node 18.18, 20.6 or later"
        ));
    }
    let path = preload.to_string_lossy();
    let escaped = path.replace('\\', "\\\\").replace('"', "\\\"");
    prepend(env, "NODE_OPTIONS", &format!("--import=\"{escaped}\""));
    // Bun reads its options split at each space, and takes no quotes.
    if path.chars().any(|c| c.is_whitespace() || c == '"') {
        return Err(format!(
            "Bun cannot load {path}, whose path has a space: the functions in api/ run on Node only"
        ));
    }
    prepend(env, "BUN_OPTIONS", &format!("--preload={path}"));
    Ok(())
}

/// Whether Node `version` takes `--import`, which it does from 18.18 and 20.6.
fn takes_import(version: Version) -> bool {
    match version.major {
        18 => version.minor >= 18,
        20 => version.minor >= 6,
        major => major > 20,
    }
}

/// `option` before any the app's own variables already set in `name`.
fn prepend(env: &mut BTreeMap<String, String>, name: &str, option: &str) {
    let value = match env.get(name).map(|own| own.trim()).filter(|own| !own.is_empty()) {
        Some(own) => format!("{option} {own}"),
        None => option.to_owned(),
    };
    env.insert(name.to_owned(), value);
}

#[cfg(test)]
#[path = "preload_tests.rs"]
mod tests;
