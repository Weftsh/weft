//! `weft-agent runtime`: the runtime service (decision 0132), run as root by the `weft-runtime` unit beside an agent
//! that is not. It holds the agent's apps in containers it can snapshot, and answers the agent's user alone.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use weft_adapter_runc::RuntimeService;

use crate::lasting::lasting;
use crate::runtime_update::{PROGRAMS, RuntimeUpdate};

/// How often the service looks at which release the agent runs, and how long it waits after a release it could not
/// take.
const LOOK_EVERY: Duration = Duration::from_secs(60);
const AFTER_FAILING: Duration = Duration::from_secs(600);

/// Where the service answers unless told (`WEFT_RUNTIME_SOCKET`): in the folder systemd makes for it.
pub(crate) const SOCKET: &str = "/run/weft-runtime/socket";

/// The settings the install writes for the agent, root's to change, whose `SSL_CERT_FILE` the service follows too.
const AGENT_SETTINGS: &str = "/etc/weft/agent.env";

/// Serves the agent whose data folder is `WEFT_DATA_DIR` (`/var/lib/weft`), keeping what it makes in
/// `WEFT_RUNTIME_HOME` (`/var/lib/weft-runtime`), for as long as the process runs. Fails when runc cannot make a
/// container here, or the agent's folder is root's.
pub fn serve_runtime(get: impl Fn(&str) -> Option<String>) -> Result<(), String> {
    let path = |key: &str, default: &str| {
        PathBuf::from(get(key).filter(|value| !value.is_empty()).unwrap_or_else(|| default.to_owned()))
    };
    // Root: raise hard/soft if needed, and write LimitNOFILE drop-ins for units installed before 0204.
    crate::nofile_limit::raise_for_this_process();
    crate::nofile_limit::reconcile_systemd_units();
    crate::ssh_keys_only::leave_commands();
    let data = path("WEFT_DATA_DIR", "/var/lib/weft");
    let home = path("WEFT_RUNTIME_HOME", "/var/lib/weft-runtime");
    let socket = path("WEFT_RUNTIME_SOCKET", SOCKET);
    let service = RuntimeService::new(&home, crate::runtimes::CGROUPS, &data)?;
    let (limits, snapshots) = service.abilities();
    say_limits(limits);
    crate::runtimes::say_freezes(snapshots);
    tracing::info!(path = %data.display(), socket = %socket.display(), "answering the agent");
    crate::ssh_guard::start();
    let service = Arc::new(service);
    let exe = std::env::current_exe().ok();
    let update = RuntimeUpdate::new(
        &data,
        &path("WEFT_RUNTIME_PROGRAMS", PROGRAMS),
        get("WEFT_RELEASES"),
        crate::releases::release_key(),
        exe.as_deref(),
        weft_contracts::VERSION,
    )
    .map(|update| {
        let own = get("SSL_CERT_FILE").filter(|v| !v.is_empty()).map(PathBuf::from);
        update.with_roots(own, Path::new(AGENT_SETTINGS))
    });
    match update {
        Ok(update) => {
            let (follows, quiets) = (Arc::clone(&service), Arc::clone(&service));
            // Ended, it would leave this service on the release it runs for good, while the agent beside it moves on:
            // the service leaves too, once the calls under way are answered, and systemd starts it again.
            let leave = move || {
                let _quiet = quiets.quiet();
                std::process::exit(1);
            };
            lasting("weft-update", move || follow(&update, &follows), leave)
                .map_err(|e| format!("cannot start the thread that follows the agent's release: {e}"))?;
        }
        Err(why) => tracing::warn!(error = why, "this runtime service does not update itself"),
    }
    service.serve(&socket)
}

fn say_limits(limits: Result<(), String>) {
    match limits {
        Ok(()) => tracing::info!("apps run in containers, each held to its limits"),
        Err(why) => tracing::warn!(error = why, "apps run in containers held to no limits"),
    }
}

/// Moves the service to each release the agent moves to: once it has its own copy, it waits for the calls under way
/// to be answered and exits, for systemd to start it again from that copy. The apps it started keep serving.
fn follow(update: &RuntimeUpdate, service: &RuntimeService) {
    loop {
        let wait = match update.wanted() {
            None => LOOK_EVERY,
            Some(version) => match update.take(&version) {
                Ok(()) => {
                    tracing::info!(version, "moving to the release the agent runs");
                    let _quiet = service.quiet();
                    std::process::exit(0);
                }
                Err(why) => {
                    tracing::error!(version, error = why, "cannot move to the release the agent runs");
                    AFTER_FAILING
                }
            },
        };
        std::thread::sleep(wait);
    }
}
