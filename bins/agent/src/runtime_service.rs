//! `weft-agent runtime`: the runtime service (decision 0132), run as root by the `weft-runtime` unit beside an agent
//! that is not. It holds the agent's apps in containers it can snapshot, and answers the agent's user alone.

use std::path::PathBuf;
use std::sync::Arc;

use weft_adapter_runc::RuntimeService;

/// Where the service answers unless told (`WEFT_RUNTIME_SOCKET`): in the folder systemd makes for it.
pub(crate) const SOCKET: &str = "/run/weft-runtime/socket";

/// Serves the agent whose data folder is `WEFT_DATA_DIR` (`/var/lib/weft`), keeping what it makes in
/// `WEFT_RUNTIME_HOME` (`/var/lib/weft-runtime`), for as long as the process runs. Fails when runc cannot make a
/// container here, or the agent's folder is root's.
pub fn serve_runtime(get: impl Fn(&str) -> Option<String>) -> Result<(), String> {
    let path = |key: &str, default: &str| {
        PathBuf::from(get(key).filter(|value| !value.is_empty()).unwrap_or_else(|| default.to_owned()))
    };
    let data = path("WEFT_DATA_DIR", "/var/lib/weft");
    let home = path("WEFT_RUNTIME_HOME", "/var/lib/weft-runtime");
    let socket = path("WEFT_RUNTIME_SOCKET", SOCKET);
    let service = RuntimeService::new(&home, crate::runtimes::CGROUPS, &data)?;
    let (limits, snapshots) = service.abilities();
    match limits {
        Ok(()) => eprintln!("apps run in containers, each held to its limits"),
        Err(why) => eprintln!("apps run in containers held to no limits: {why}"),
    }
    match snapshots {
        Ok(()) => eprintln!("frozen apps are snapshotted with CRIU, and woken where they were"),
        Err(why) => eprintln!("frozen apps are stopped, and started afresh when woken: {why}"),
    }
    eprintln!("answering the agent of {} on {}", data.display(), socket.display());
    Arc::new(service).serve(&socket)
}
