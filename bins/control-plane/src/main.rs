//! `weft-control-plane`: serve the API until interrupted.

use weft_adapter_fakes::{MemoryDeployments, MemoryJobs, MemoryProjects, MemoryServers};
use weft_adapter_postgres::PgStores;
use weft_adapter_system::{RandomIds, SystemClock};
use weft_control_plane::{AppState, Config, InMemory, Postgres, Stores, router};

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let config = Config::from_env(|key| std::env::var(key).ok())?;
    match &config.database_url {
        Some(url) => {
            let stores =
                PgStores::connect(url).await.map_err(|e| anyhow::anyhow!("WEFT_DATABASE_URL: {e}"))?;
            eprintln!("projects, deployments and jobs are kept in Postgres");
            let stores = (stores.clone(), stores.clone(), stores.clone(), stores);
            serve(AppState::<Postgres>::new(stores, RandomIds, SystemClock, &config), &config).await
        }
        None => {
            eprintln!(
                "projects, deployments and jobs are kept in memory: set WEFT_DATABASE_URL to keep them"
            );
            let stores = (
                MemoryProjects::default(),
                MemoryDeployments::default(),
                MemoryJobs::default(),
                MemoryServers::default(),
            );
            serve(AppState::<InMemory>::new(stores, RandomIds, SystemClock, &config), &config).await
        }
    }
}

async fn serve<S: Stores>(state: AppState<S>, config: &Config) -> anyhow::Result<()> {
    let listener = tokio::net::TcpListener::bind(config.listen).await?;
    eprintln!("weft control plane on http://{}", listener.local_addr()?);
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
