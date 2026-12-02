//! `weft-router`: serve the builds on this server until interrupted.

use std::net::SocketAddr;
use std::sync::Arc;

use std::time::Duration;

use weft_router::{Config, RouterState, UnixAgent, router};

/// How often the router looks for apps idle past their limit.
const FREEZE_SWEEP: Duration = Duration::from_secs(15);

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let config = Config::from_env(|key| std::env::var(key).ok())?;
    let agent = UnixAgent::at(config.data_dir.join(weft_contracts::AGENT_SOCKET));
    let state = Arc::new(RouterState::new(&config.data_dir).with_scheme(&config.scheme).with_agent(agent));
    // Idle previews freeze and wake through the agent (decision 0017): first learn what is frozen, then
    // look for idle apps every few seconds.
    let hello = Arc::clone(&state);
    tokio::spawn(async move { hello.say_hello().await });
    let sweep = Arc::clone(&state);
    tokio::spawn(async move {
        loop {
            tokio::time::sleep(FREEZE_SWEEP).await;
            sweep.freeze_idle_apps().await;
        }
    });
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
