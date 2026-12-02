//! `weft-control-plane`: serve the API until interrupted.

use weft_adapter_fakes::{MemoryDeployments, MemoryJobs, MemoryProjects, MemoryServers};
use weft_adapter_system::{RandomIds, SystemClock};
use weft_control_plane::{AppState, Config, InMemory, router};

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let config = Config::from_env(|key| std::env::var(key).ok())?;
    let stores = (
        MemoryProjects::default(),
        MemoryDeployments::default(),
        MemoryJobs::default(),
        MemoryServers::default(),
    );
    let state = AppState::<InMemory>::new(stores, RandomIds, SystemClock, &config);
    let listener = tokio::net::TcpListener::bind(config.listen).await?;
    eprintln!("weft control plane on http://{}", listener.local_addr()?);
    eprintln!("projects, deployments and jobs are kept in memory until the Postgres adapter lands");
    if config.agent_token.is_none() {
        eprintln!("agents are off: set WEFT_AGENT_TOKEN to let servers claim builds");
    }
    axum::serve(listener, router(state)).with_graceful_shutdown(shutdown()).await?;
    Ok(())
}

async fn shutdown() {
    // If the signal handler cannot be installed, run until killed rather than stop at once.
    if tokio::signal::ctrl_c().await.is_err() {
        std::future::pending::<()>().await;
    }
}
