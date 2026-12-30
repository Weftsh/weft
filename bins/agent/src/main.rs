//! `weft-agent`: claim and run jobs until stopped, or until it has taken a release (decision 0069), for systemd to
//! start it; or, as `weft-agent runtime`, the runtime service beside an agent that is not root (decision 0132); or, as
//! `weft-agent ssh-keys-only` and `weft-agent ssh-guard`, what root runs as `weft-ssh-keys-only` (decision 2034) and
//! `weft-ssh-guard` (decision 2042).
//!
//! Ctrl-C or SIGTERM finishes the job under way and exits, leaving the apps running for the next agent to take
//! over (an upgrade or a restart keeps them serving, decision 0034); a second signal exits at once, and the next
//! agent takes them over all the same.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use weft_agent::{Agent, Config, LinesLeaving};

/// jemalloc in place of the C library's allocator (decision 0103).
#[global_allocator]
static ALLOCATOR: tikv_jemallocator::Jemalloc = tikv_jemallocator::Jemalloc;

fn main() -> anyhow::Result<()> {
    let mut words = std::env::args().skip(1);
    let first = words.next();
    // Commands, not services: each says what it did and ends.
    if first.as_deref() == Some("ssh-keys-only") {
        std::process::exit(weft_agent::ssh_keys_only::on_this_server(&words.collect::<Vec<_>>()));
    }
    if first.as_deref() == Some("ssh-guard") {
        std::process::exit(weft_agent::ssh_guard::command::on_this_server(&words.collect::<Vec<_>>()));
    }
    // What the agent says of each job, in its span (decision 0172).
    let lines = LinesLeaving::default();
    tracing::subscriber::set_global_default(weft_agent::lines::subscriber(lines.clone()))?;
    // `weft-agent runtime`: the runtime service, run as root beside an agent that is not (decision 0132). It makes no
    // claim, so nothing ever has it send its lines.
    if first.as_deref() == Some("runtime") {
        tracing::info!(version = weft_contracts::VERSION, "weft runtime service");
        return weft_agent::serve_runtime(|key| std::env::var(key).ok()).map_err(anyhow::Error::msg);
    }
    let config = Config::from_env(|key| std::env::var(key).ok())?;
    say_who_it_is(&config);
    let stop = stop_when_signalled()?;
    let agent = Agent::standard(config)?;
    agent.sends_lines(&lines);
    say_whether_it_updates(&agent);
    // The router asks here for idle apps to be frozen and woken.
    agent.listen()?;
    let ran = agent.run_until(&stop);
    agent.hand_over_apps();
    drop(agent);
    if ran.is_err() {
        // systemd starts an agent again once it ends: one that ran on with a loop gone would never be.
        anyhow::bail!("one of the agent's loops failed (above), so it stops, for systemd to start it again");
    }
    tracing::info!("stopped");
    Ok(())
}

fn say_who_it_is(config: &Config) {
    tracing::info!(
        version = weft_contracts::VERSION,
        control_plane = config.control_plane,
        server = %config.server,
        "weft agent"
    );
    tracing::info!(
        space_percent = config.disk_floor.space_percent(),
        inodes_percent = config.disk_floor.files_percent(),
        path = %config.data_dir.display(),
        "keeps some of the disk its data is on free for the apps it runs (WEFT_DISK_FLOOR)"
    );
}

/// What a first signal sets, for the agent to stop once the job under way is done. A second one ends it at once.
fn stop_when_signalled() -> anyhow::Result<Arc<AtomicBool>> {
    let stop = Arc::new(AtomicBool::new(false));
    let signalled = Arc::clone(&stop);
    ctrlc::set_handler(move || {
        if signalled.swap(true, Ordering::SeqCst) {
            std::process::exit(130);
        }
        tracing::info!(
            "stopping: the job under way finishes; the apps keep running for the next agent (signal again to leave now)"
        );
    })?;
    Ok(stop)
}

fn say_whether_it_updates(agent: &Agent) {
    match agent.why_not_updating() {
        Some(why) => tracing::warn!(error = why, "this agent does not update itself"),
        None => tracing::info!("this agent takes the releases Weft signs, as the control plane names them"),
    }
}
