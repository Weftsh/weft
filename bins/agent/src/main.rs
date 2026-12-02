//! `weft-agent`: claim and run jobs until stopped.
//!
//! Ctrl-C or SIGTERM finishes the job under way, stops the apps this agent runs, and exits; a second signal
//! exits at once (the next agent stops the apps it left).

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use weft_agent::{Agent, Config};

fn main() -> anyhow::Result<()> {
    let config = Config::from_env(|key| std::env::var(key).ok())?;
    eprintln!("weft agent {} for {} on {}", env!("CARGO_PKG_VERSION"), config.control_plane, config.server);
    let stop = Arc::new(AtomicBool::new(false));
    let signalled = Arc::clone(&stop);
    ctrlc::set_handler(move || {
        if signalled.swap(true, Ordering::SeqCst) {
            std::process::exit(130);
        }
        eprintln!("stopping: the job under way finishes, then the apps stop (signal again to leave now)");
    })?;
    let agent = Agent::standard(config)?;
    // The router asks here for idle apps to be frozen and woken.
    agent.listen()?;
    agent.run_until(&stop);
    drop(agent);
    eprintln!("stopped");
    Ok(())
}
