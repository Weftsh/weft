//! `weft-agent`: claim and run jobs until stopped.

use weft_agent::{Agent, Config};

fn main() -> anyhow::Result<()> {
    let config = Config::from_env(|key| std::env::var(key).ok())?;
    eprintln!("weft agent {} for {} on {}", env!("CARGO_PKG_VERSION"), config.control_plane, config.server);
    Agent::standard(config)?.run_forever();
    Ok(())
}
