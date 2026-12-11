//! `weft-agent`: claim and run jobs until stopped, or until it has taken a release (decision 0069), for systemd to
//! start it; or, as `weft-agent runtime`, the runtime service beside an agent that is not root (decision 0132).
//!
//! Ctrl-C or SIGTERM finishes the job under way and exits, leaving the apps running for the next agent to take
//! over (an upgrade or a restart keeps them serving, decision 0034); a second signal exits at once, and the next
//! agent takes them over all the same.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use weft_agent::{Agent, Config};

/// jemalloc in place of the C library's allocator (decision 0103).
#[global_allocator]
static ALLOCATOR: tikv_jemallocator::Jemalloc = tikv_jemallocator::Jemalloc;

fn main() -> anyhow::Result<()> {
    // What the agent says of each job, in its span (decision 0172).
    tracing::subscriber::set_global_default(weft_agent::lines::subscriber())?;
    // `weft-agent runtime`: the runtime service, run as root beside an agent that is not (decision 0132).
    if std::env::args().nth(1).as_deref() == Some("runtime") {
        eprintln!("weft runtime service {}", weft_contracts::VERSION);
        return weft_agent::serve_runtime(|key| std::env::var(key).ok()).map_err(anyhow::Error::msg);
    }
    let config = Config::from_env(|key| std::env::var(key).ok())?;
    eprintln!("weft agent {} for {} on {}", weft_contracts::VERSION, config.control_plane, config.server);
    eprintln!(
        "keeps {}% of the space and {}% of the inodes of the disk {} is on free for the apps it runs (WEFT_DISK_FLOOR)",
        config.disk_floor.space_percent(),
        config.disk_floor.files_percent(),
        config.data_dir.display()
    );
    let stop = Arc::new(AtomicBool::new(false));
    let signalled = Arc::clone(&stop);
    ctrlc::set_handler(move || {
        if signalled.swap(true, Ordering::SeqCst) {
            std::process::exit(130);
        }
        eprintln!(
            "stopping: the job under way finishes; the apps keep running for the next agent (signal again to leave now)"
        );
    })?;
    let agent = Agent::standard(config)?;
    match agent.why_not_updating() {
        Some(why) => eprintln!("this agent does not update itself: {why}"),
        None => eprintln!("this agent takes the releases Weft signs, as the control plane names them"),
    }
    // The router asks here for idle apps to be frozen and woken.
    agent.listen()?;
    let ran = agent.run_until(&stop);
    agent.hand_over_apps();
    drop(agent);
    if ran.is_err() {
        // systemd starts an agent again once it ends: one that ran on with a loop gone would never be.
        anyhow::bail!("one of the agent's loops failed (above), so it stops, for systemd to start it again");
    }
    eprintln!("stopped");
    Ok(())
}
