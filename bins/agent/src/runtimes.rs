//! What a server's apps run in (decision 0047): containers where runc can make them (one is made and removed
//! as the agent starts, to be sure), each held to its limits when the agent is root, or plain processes of the
//! agent's user (`WEFT_RUNTIME` chooses). The agent says which as it starts, and why when it is not containers
//! with limits; and whether a frozen app is snapshotted (decision 0052), and why not.
//!
//! A server moved from one to the other has its apps started again, once, in the new one: what the other left
//! running is stopped, so no app runs twice.

use std::path::Path;

use weft_adapter_process::ProcessRuntime;
use weft_adapter_runc::RuncRuntime;
use weft_ports::Runtime;

use crate::config::{Config, RuntimeChoice};

/// Where every container's cgroup is made, under each hierarchy.
const CGROUPS: &str = "/weft";

pub(crate) fn chosen(config: &Config) -> std::io::Result<Box<dyn Runtime + Send + Sync>> {
    let runtime = pick(config)?;
    match runtime.snapshots() {
        Ok(()) => eprintln!("frozen apps are snapshotted with CRIU, and woken where they were"),
        Err(why) => eprintln!("frozen apps are stopped, and started afresh when woken: {why}"),
    }
    Ok(runtime)
}

fn pick(config: &Config) -> std::io::Result<Box<dyn Runtime + Send + Sync>> {
    let processes = config.data_dir.join("run");
    let containers = config.data_dir.join("containers");
    if config.runtime == RuntimeChoice::Processes {
        eprintln!("apps run as plain processes of the agent's user (WEFT_RUNTIME=processes)");
        if containers.exists() {
            RuncRuntime::new(&containers, CGROUPS).map(drop).ok();
        }
        return Ok(Box::new(ProcessRuntime::new(processes)?));
    }
    let made = RuncRuntime::new(&containers, CGROUPS).and_then(|runtime| match runtime.check() {
        Ok(()) => Ok(runtime),
        Err(why) => Err(std::io::Error::other(format!("runc cannot make a container here: {why}"))),
    });
    match made {
        Ok(runtime) => {
            if runtime.holds_limits() {
                eprintln!("apps run in containers, each held to its limits");
            } else {
                eprintln!("apps run in containers, isolated but held to no limits: the agent is not root");
            }
            retire(&processes)?;
            Ok(Box::new(runtime))
        }
        Err(error) if config.runtime == RuntimeChoice::Either => {
            eprintln!("apps run as plain processes of the agent's user, isolated from nothing: {error}");
            Ok(Box::new(ProcessRuntime::new(processes)?))
        }
        Err(error) => Err(std::io::Error::new(error.kind(), format!("WEFT_RUNTIME=containers: {error}"))),
    }
}

/// Stops the processes an agent running plain processes left in `dir`: taking them over and dropping the
/// runtime stops them.
fn retire(dir: &Path) -> std::io::Result<()> {
    if dir.exists() {
        drop(ProcessRuntime::new(dir)?);
    }
    Ok(())
}
