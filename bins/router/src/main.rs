//! `weft-router`: serve the builds on this server until interrupted.

use std::sync::Arc;

use weft_router::{Config, RouterState, router};

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let config = Config::from_env(|key| std::env::var(key).ok())?;
    let state = Arc::new(RouterState::new(&config.data_dir));
    let listener = tokio::net::TcpListener::bind(config.listen).await?;
    eprintln!("weft router on http://{} serving {}", listener.local_addr()?, config.data_dir.display());
    axum::serve(listener, router(state)).with_graceful_shutdown(shutdown()).await?;
    Ok(())
}

async fn shutdown() {
    if tokio::signal::ctrl_c().await.is_err() {
        std::future::pending::<()>().await;
    }
}
