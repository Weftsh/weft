//! `weft-router`: serve the builds on this server until interrupted.

use std::net::SocketAddr;
use std::sync::Arc;

use weft_router::{Config, RouterState, router};

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let config = Config::from_env(|key| std::env::var(key).ok())?;
    let state = Arc::new(RouterState::new(&config.data_dir).with_scheme(&config.scheme));
    let listener = tokio::net::TcpListener::bind(config.listen).await?;
    eprintln!("weft router on http://{} serving {}", listener.local_addr()?, config.data_dir.display());
    // The visitor's address, for the X-Forwarded-For an app is told.
    let service = router(state).into_make_service_with_connect_info::<SocketAddr>();
    axum::serve(listener, service).with_graceful_shutdown(shutdown()).await?;
    Ok(())
}

async fn shutdown() {
    if tokio::signal::ctrl_c().await.is_err() {
        std::future::pending::<()>().await;
    }
}
