//! The one container an agent makes as it starts, to be sure containers can be made on this server at all.

use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use weft_domain::AppLimits;
use weft_ports::{ProcessSpec, Runtime};

use crate::log;
use crate::{Engine, RuncRuntime};

/// gVisor's platform that runs wherever runsc does, if slowly: each system call is caught with `ptrace`.
pub(crate) const ANYWHERE: &str = "ptrace";

/// How long the container gets to say its word.
pub(crate) const GRACE: Duration = Duration::from_secs(5);

/// What a check runs: eight commands, each started by the shell and waited for, then a word. A command that waits
/// for another it started is where a runsc built wrong dies (Ubuntu 26.04's sentry panics as the shell waits, decision
/// 0107), so a check that only said its word would pass a runtime no app or build could run on.
pub(crate) const CHECK: &str = "for i in 1 2 3 4 5 6 7 8; do sh -c :; done; echo weft-check";

/// What a check that did not hear its word answers: what the container said, and under gVisor what to do when its
/// sandbox died.
pub(crate) fn unheard(engine: &Engine, what: &str, said: &str) -> String {
    match engine {
        Engine::Runc => format!("a test {what} said {said:?}"),
        Engine::Gvisor { .. } => format!(
            "a test {what} said {said:?}; if runsc's sandbox died as a command waited for another it started, as \
             Ubuntu 26.04's runsc does (decision 0107), install runsc from gVisor's own repository"
        ),
    }
}

impl RuncRuntime {
    /// A runtime whose containers gVisor makes (decision 0107), on `platform`; or else on runsc's own default where
    /// a container runs on it, and on `ptrace`, which runs wherever runsc does, where none does (a machine that
    /// cannot give the default what it needs, as some nested virtual machines cannot). Fails when runsc cannot be
    /// run here.
    pub fn gvisor(dir: impl Into<PathBuf>, cgroups: &str, platform: Option<String>) -> std::io::Result<Self> {
        let dir = dir.into();
        if platform.is_some() {
            return Self::with_engine(dir, cgroups, Engine::Gvisor { platform });
        }
        let default = Self::with_engine(&dir, cgroups, Engine::Gvisor { platform: None })?;
        if default.check().is_ok() {
            return Ok(default);
        }
        drop(default);
        Self::with_engine(dir, cgroups, Engine::Gvisor { platform: Some(ANYWHERE.to_owned()) })
    }

    /// Makes one container that says a word and ends, and removes it: whether containers can be made on this
    /// server at all, which an installed runc or runsc does not promise (a kernel or security policy that refuses
    /// user namespaces refuses rootless ones; a platform of gVisor's the machine cannot give never runs one).
    /// Answers why not when it cannot.
    pub fn check(&self) -> Result<(), String> {
        const ID: &str = "weft-check";
        let build = self.dir.join("check");
        std::fs::create_dir_all(&build)
            .and_then(|()| std::fs::set_permissions(&build, std::fs::Permissions::from_mode(0o755)))
            .map_err(|e| format!("cannot make its folder: {e}"))?;
        let spec = ProcessSpec {
            id: ID.to_owned(),
            command: CHECK.to_owned(),
            build: build.clone(),
            dir: build,
            env: Vec::new(),
            limits: AppLimits::for_environment(weft_domain::EnvTarget::Preview),
            image: None,
            toolchain: Vec::new(),
            calls: None,
        };
        let ran = self.start(&spec).map_err(|e| e.to_string()).and_then(|()| {
            let started = Instant::now();
            while self.status(ID).is_some_and(|s| s == "running") && started.elapsed() < GRACE {
                std::thread::sleep(Duration::from_millis(10));
            }
            let said = log::tail(&self.log(ID));
            if said.trim() == "weft-check" {
                Ok(())
            } else {
                Err(unheard(&self.oci.engine, "container", &said))
            }
        });
        drop(self.stop(ID));
        drop(std::fs::remove_file(self.log(ID)));
        ran
    }
}

#[cfg(test)]
#[path = "check_tests.rs"]
mod tests;
