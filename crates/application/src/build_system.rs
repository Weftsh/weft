//! The system a build runs on in place of the server's (decision 0158): Ruby's, for a Jekyll or Middleman site, which
//! the agent prepares from its image the first time its server needs it; and what that system gives the build's
//! commands: its image's variables and Vercel's for its tools, and the programs its tools install in the project.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use weft_domain::{BuildSystem, ImageConfig};

use crate::server_build::BuildTools;

/// A system prepared on this server, from its image.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PreparedSystem {
    /// Its filesystem, which a build's commands see as their whole system.
    pub root: PathBuf,
    /// How its image runs: its variables.
    pub image: ImageConfig,
    /// The image it came from, as the build's log names it.
    pub from: String,
    /// It was pulled for this build, not kept from an earlier one.
    pub pulled: bool,
}

/// Prepares `system` on this server, or says why it cannot.
pub type PrepareSystem<'a> = dyn Fn(BuildSystem) -> Result<PreparedSystem, String> + 'a;

/// What a build's commands run on and with, when its preset names a system.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct System {
    pub(crate) root: PathBuf,
    /// The image's variables, then the system's for its tools, each name once, the later winning.
    // A published image's and Weft's own, no project's.
    // ast-grep-ignore: secret-by-another-name-in-derived-debug
    env: BTreeMap<String, String>,
    /// Where its tools put the programs they install in the project: found by every command.
    pub(crate) programs: Vec<PathBuf>,
}

impl System {
    /// The variables a command runs with: the system's, then the build's own (`env`), which win.
    pub(crate) fn with(&self, env: &[(String, String)]) -> Vec<(String, String)> {
        let mut merged = self.env.clone();
        merged.extend(env.iter().cloned());
        merged.into_iter().collect()
    }
}

/// The system `system` names for a build of the project in `dir`, said in the build's log, or none; why a build that
/// names one cannot have it.
pub(crate) fn prepare(
    tools: &BuildTools<'_>,
    system: Option<BuildSystem>,
    dir: &Path,
) -> Result<Option<System>, String> {
    let Some(system) = system else {
        return Ok(None);
    };
    let name = system.name();
    let Some(prepare) = tools.systems else {
        return Err(format!("this site builds on {name}'s system, which this server cannot provide"));
    };
    let prepared = prepare(system).map_err(|reason| format!("{name}'s system could not be had: {reason}"))?;
    let how = if prepared.pulled { "pulled" } else { "kept on this server" };
    (tools.say)(&format!("{name}'s system, {}, {how}", prepared.from));
    // Not its `PATH`: a runner that holds a build apart gives the standard one, after the programs and the toolchain,
    // and one that does not keeps the server's.
    let image = prepared.image.env.into_iter().filter(|(name, _)| name != "PATH");
    let mut env: BTreeMap<String, String> = image.collect();
    env.extend(system.variables(dir));
    Ok(Some(System { root: prepared.root, env, programs: system.programs(dir) }))
}
