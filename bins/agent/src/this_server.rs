//! What the agent finds out about its own server, to say in every call: its memory, its processors and its router's
//! key.

/// The processors the system gives this agent, and so its apps (they run in its cgroup): its CPU quota and the
/// processors it may run on, where they are fewer than the server's.
pub(crate) fn processors() -> Option<u32> {
    std::thread::available_parallelism().ok().and_then(|n| u32::try_from(n.get()).ok())
}

/// The server's memory from `/proc/meminfo`, in megabytes; `None` where there is none (a laptop that is not
/// Linux), and the control plane then takes the server to have room.
pub(crate) fn memory() -> Option<u64> {
    let info = std::fs::read_to_string("/proc/meminfo").ok()?;
    let line = info.lines().find(|line| line.starts_with("MemTotal:"))?;
    let kilobytes: u64 = line.split_whitespace().nth(1)?.parse().ok()?;
    Some(kilobytes / 1024)
}

/// The public half of the server's router key, made in its data folder first if it has none (decision 0167); none,
/// said once, when it cannot be kept there, and then no call from another of the team's servers reaches this one's apps.
pub(crate) fn router_key(data_dir: &std::path::Path) -> Option<String> {
    match weft_adapter_crypto::RouterKey::kept_at(&data_dir.join(weft_contracts::ROUTER_KEY_FILE)) {
        Ok(key) => Some(key.public_key()),
        Err(error) => {
            tracing::error!(%error, "the router's key could not be kept, so no other server's call reaches here");
            None
        }
    }
}
