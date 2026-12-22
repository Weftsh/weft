//! The limits each container was last held to, kept beside it (`<dir>/<id>.limits`), so a runtime that takes it over
//! holds it to them again (`restore`). An agent that is not root needs that: a restart of its systemd unit turns the
//! controllers of the cgroup it was handed off and on again, which leaves every container in it running but held to
//! nothing (decision 0078). Where the agent is root, its containers' cgroups are outside its unit's, and holding them
//! to what they were held to changes nothing.

use std::path::PathBuf;

use weft_domain::AppLimits;

use crate::config;
use crate::runtime::RuncRuntime;

fn file(runtime: &RuncRuntime, id: &str) -> PathBuf {
    runtime.dir.join(format!("{id}.limits"))
}

/// Keeps `limits` as what the container `id` is held to.
pub(crate) fn remember(runtime: &RuncRuntime, id: &str, limits: AppLimits) -> std::io::Result<()> {
    let text = format!("{} {} {}\n", limits.memory_mb, limits.cpu_millis, limits.pids);
    std::fs::write(file(runtime, id), text)
}

/// What the container `id` was last held to, when that was kept.
pub(crate) fn remembered(runtime: &RuncRuntime, id: &str) -> Option<AppLimits> {
    parse(&std::fs::read_to_string(file(runtime, id)).ok()?)
}

fn parse(text: &str) -> Option<AppLimits> {
    let mut numbers = text.split_whitespace();
    let limits = AppLimits {
        memory_mb: numbers.next()?.parse().ok()?,
        cpu_millis: numbers.next()?.parse().ok()?,
        pids: numbers.next()?.parse().ok()?,
    };
    numbers.next().is_none().then_some(limits)
}

pub(crate) fn forget(runtime: &RuncRuntime, id: &str) {
    drop(std::fs::remove_file(file(runtime, id)));
}

/// Holds the container `id` to `limits` in place (`runc update`, or its cgroup's files under gVisor, whose runsc
/// has no such command), and keeps them once it is.
pub(crate) fn update(runtime: &RuncRuntime, id: &str, limits: AppLimits) -> Result<(), String> {
    if runtime.oci.engine.gvisor() {
        let parent = runtime.cgroups.as_ref().map_err(Clone::clone)?;
        crate::limits::write(&format!("{parent}/{id}"), limits, runtime.host.swap)?;
        return remember(runtime, id, limits)
            .map_err(|e| format!("held to its limits, but they were not kept: {e}"));
    }
    let mut command = runtime.runc();
    command.arg("update").args(config::update_flags(limits, runtime.host.swap)).arg(id);
    let output = weft_os::output_within(&mut command, crate::cli::QUICK).map_err(|e| e.to_string())?;
    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr).trim().to_owned());
    }
    remember(runtime, id, limits).map_err(|e| format!("held to its limits, but they were not kept: {e}"))
}

/// Holds a container taken over to what it was last held to; nothing where the runtime holds no limits, or for a
/// container whose limits were not kept. Why not, when it could not be.
pub(crate) fn restore(runtime: &RuncRuntime, id: &str) -> Result<(), String> {
    match (&runtime.cgroups, remembered(runtime, id)) {
        (Ok(_), Some(limits)) => update(runtime, id, limits),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_back_the_limits_it_kept_and_nothing_else() {
        let limits = AppLimits { memory_mb: 512, cpu_millis: 1000, pids: 1024 };
        assert_eq!(parse("512 1000 1024\n"), Some(limits));
        assert_eq!(parse("512 1000"), None);
        assert_eq!(parse("512 1000 1024 7"), None);
        assert_eq!(parse("lots 1000 1024"), None);
        assert_eq!(parse(""), None);
    }
}
