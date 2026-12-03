//! `weft-control-plane`: serve the API until interrupted.

use weft_adapter_crypto::{Ed25519Signer, HmacSha256, XChaChaSealer};
use weft_adapter_fakes::{
    MemoryAccounts, MemoryBypass, MemoryDeployments, MemoryDomains, MemoryEnv, MemoryJobs, MemoryLogs,
    MemoryProjects, MemoryServers,
};
use weft_adapter_github::GitHubOAuth;
use weft_adapter_postgres::PgStores;
use weft_adapter_system::{RandomIds, SystemClock};
use weft_adapter_vercel::VercelApi;
use weft_control_plane::changes::Changes;
use weft_control_plane::{AppState, Config, InMemory, Postgres, Stores, router};

/// What servers' keys are signed for, so their key is derived apart from every other (decision 0041).
const SERVER_KEYS: &str = "weft server keys v1";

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
            let stores = (
                s.clone(),
                s.clone(),
                s.clone(),
                s.clone(),
                s.clone(),
                s.clone(),
                s.clone(),
                s.clone(),
                s.clone(),
                s.clone(),
                s.clone(),
                s,
            );
            // Claims held here hear of changes made on the other control planes on this database (decision 0043).
            let changes = Changes::shared(stores.0.change_feed())
                .await
                .map_err(|e| anyhow::anyhow!("listening for changes on WEFT_DATABASE_URL: {e}"))?;
            let state = AppState::<Postgres>::new(stores, RandomIds, SystemClock, sealer, &config)
                .with_changes(changes);
            serve(with_github(state, &config), &config).await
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
                MemoryAccounts::default(),
                weft_adapter_fakes::MemoryClouds::default(),
                weft_adapter_fakes::MemoryActivity::default(),
                weft_adapter_fakes::MemoryIdempotency::default(),
            );
            let state = AppState::<InMemory>::new(stores, RandomIds, SystemClock, sealer, &config);
            serve(with_github(state, &config), &config).await
        }
    }
}

/// GitHub's webhook, sign-in and pull request comments, each when it is configured, and preview grants signed with the key derived
/// from the secret key (decision 0014).
fn with_github<S: Stores>(state: AppState<S>, config: &Config) -> AppState<S> {
    // Importing needs nothing set up: each import brings its own Vercel token.
    let state =
        state.with_importer(config.vercel_api.as_deref().map_or_else(VercelApi::default, VercelApi::at));
    let state = match &config.posthog {
        Some(posthog) => {
            eprintln!("product analytics go to PostHog at {}", posthog.host);
            state.with_analytics(weft_adapter_posthog::PostHog::new(&posthog.host, &posthog.key))
        }
        None => state,
    };
    let state = match &config.github_token {
        Some(token) => {
            eprintln!("pull requests get their preview's link as a comment");
            state.with_pull_requests(weft_adapter_github::GitHubPullRequests::at(
                token,
                &config.github_urls.api,
            ))
        }
        None => state,
    };
    let state = match config.secret_key.as_deref().map(Ed25519Signer::derived_from) {
        Some(Ok(signer)) => state.with_signer(signer),
        _ => state,
    };
    let state = match config.secret_key.as_deref() {
        Some(key) => state.with_server_keys(HmacSha256::derived_from(key, SERVER_KEYS)),
        None => state,
    };
    let state = match &config.github_webhook_secret {
        Some(secret) => state.with_github_webhook(HmacSha256::new(secret)),
        None => state,
    };
    match &config.github_app {
        Some(app) => {
            eprintln!("people sign in with GitHub at {}/v1/auth/github", config.public_url);
            let urls = &config.github_urls;
            state.with_github(GitHubOAuth::at(&app.client_id, &app.client_secret, &urls.web, &urls.api))
        }
        None => {
            eprintln!(
                "GitHub sign-in is off: set WEFT_GITHUB_CLIENT_ID and WEFT_GITHUB_CLIENT_SECRET to turn it on"
            );
            state
        }
    }
}

async fn serve<S: Stores>(state: AppState<S>, config: &Config) -> anyhow::Result<()> {
    let listener = tokio::net::TcpListener::bind(config.listen).await?;
    eprintln!("weft control plane on http://{}", listener.local_addr()?);
    if config.agent_token.is_none() {
        eprintln!("servers' agents call in with their own keys; set WEFT_AGENT_TOKEN to start one by hand");
    }
    tokio::spawn(weft_control_plane::autoscaler::run(state.clone()));
    let changes = state.changes.clone();
    let stopping = async move {
        shutdown().await;
        changes.close();
    };
    axum::serve(listener, router(state)).with_graceful_shutdown(stopping).await?;
    Ok(())
}

async fn shutdown() {
    // If the signal handler cannot be installed, run until killed rather than stop at once.
    if tokio::signal::ctrl_c().await.is_err() {
        std::future::pending::<()>().await;
    }
}
