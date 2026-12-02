//! `weft-control-plane`: serve the API until interrupted.

use weft_adapter_crypto::{HmacSha256, XChaChaSealer};
use weft_adapter_fakes::{
    MemoryBypass, MemoryDeployments, MemoryDomains, MemoryEnv, MemoryJobs, MemoryLogs, MemoryProjects,
    MemoryServers,
};
use weft_adapter_postgres::PgStores;
use weft_adapter_system::{RandomIds, SystemClock};
use weft_control_plane::{AppState, Config, InMemory, Postgres, Stores, router};

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let config = Config::from_env(|key| std::env::var(key).ok())?;
    let sealer = match &config.secret_key {
        Some(key) => XChaChaSealer::from_hex(key)?,
        None => XChaChaSealer::ephemeral(),
    };
    match &config.database_url {
        Some(url) => {
            let stores =
                PgStores::connect(url).await.map_err(|e| anyhow::anyhow!("WEFT_DATABASE_URL: {e}"))?;
            eprintln!("projects, deployments, jobs and variables are kept in Postgres");
            // One pool serves every store.
            let s = stores;
            let stores = (s.clone(), s.clone(), s.clone(), s.clone(), s.clone(), s.clone(), s.clone(), s);
            let state = AppState::<Postgres>::new(stores, RandomIds, SystemClock, sealer, &config);
            serve(with_webhook(state, &config), &config).await
        }
        None => {
            eprintln!(
                "projects, deployments, jobs and variables are kept in memory: set WEFT_DATABASE_URL and \
                 WEFT_SECRET_KEY to keep them"
            );
            let stores = (
                MemoryProjects::default(),
                MemoryDeployments::default(),
                MemoryJobs::default(),
                MemoryServers::default(),
                MemoryEnv::default(),
                MemoryLogs::default(),
                MemoryDomains::default(),
                MemoryBypass::default(),
            );
            let state = AppState::<InMemory>::new(stores, RandomIds, SystemClock, sealer, &config);
            serve(with_webhook(state, &config), &config).await
        }
    }
}

fn with_webhook<S: Stores>(state: AppState<S>, config: &Config) -> AppState<S> {
    match &config.github_webhook_secret {
        Some(secret) => state.with_github_webhook(HmacSha256::new(secret)),
        None => state,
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
